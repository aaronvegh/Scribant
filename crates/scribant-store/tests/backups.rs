//! The instance's own backups in the store (spec 6.9, decision 0190), against a real
//! PostgreSQL:
//!
//! - Owners and Admins see and set them, and ask for one; nobody else does. Each change is
//!   audited, without the bucket's secret.
//! - Settings that are not ones are refused: a time zone PostgreSQL does not know, a bucket
//!   with no secret, a kept secret for another service.
//! - The backup service finds a backup due once for each of the schedule's times, in the
//!   schedule's own time zone, again an hour after a failure, and whenever one is asked for.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::World;
use scribant_authz::OrgRole;
use scribant_model::{Clock, SetClock};
use scribant_store::{
    BackupBucket, BackupDue, BackupOutcome, BackupPlace, BackupSchedule, NewBackupSettings, Store,
    StoreError,
};
use time::Duration;
use time::macros::datetime;

fn nightly() -> BackupSchedule {
    BackupSchedule {
        every_hours: 24,
        at_hour: 3,
        time_zone: "America/Toronto".into(),
        keep_days: 7,
    }
}

fn to_folder(schedule: BackupSchedule) -> NewBackupSettings {
    NewBackupSettings {
        schedule,
        place: BackupPlace::Folder,
        sealed_secret: None,
    }
}

fn bucket(endpoint: &str) -> BackupBucket {
    BackupBucket {
        bucket: "backups".into(),
        region: "us-east-1".into(),
        endpoint: Some(endpoint.into()),
        access_key_id: "AKIDEXAMPLE".into(),
    }
}

async fn took(store: &Store, due: BackupDue, result: Result<(String, u64), String>) {
    let started_at = store.backup_began().await.unwrap();
    store
        .backup_finished(&BackupOutcome {
            due,
            place: "folder",
            started_at,
            result,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn owners_and_admins_set_backups_and_nobody_else_sees_them() {
    let w: World = common::world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let cleo = w.store.create_user(&w.ctx, "Cleo").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, cleo, OrgRole::Admin)
        .await
        .unwrap();
    let (member, admin) = (w.ctx_as(ben), w.ctx_as(cleo));

    // Before anything is set: no schedule, the install's folder, and a service never seen.
    let status = w.store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(status.schedule, BackupSchedule::default());
    assert_eq!(status.schedule.every_hours, 0);
    assert_eq!(status.place, BackupPlace::Folder);
    assert!(status.service_seen_at.is_none() && status.last.is_none() && status.kept.is_none());

    for refused in [
        w.store.backup_status(&member).await.err(),
        w.store
            .set_backups(&member, &to_folder(nightly()))
            .await
            .err(),
        w.store.ask_for_backup(&member).await.err(),
    ] {
        assert!(
            matches!(refused, Some(StoreError::Forbidden { .. })),
            "a member is refused, not {refused:?}"
        );
    }
    assert!(w.store.backup_status(&admin).await.is_ok());

    w.store
        .set_backups(&admin, &to_folder(nightly()))
        .await
        .unwrap();
    let status = w.store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(status.schedule, nightly());

    // What is not a setting is refused, and changes nothing.
    let mut nowhere = nightly();
    nowhere.time_zone = "Mars/Olympus_Mons".into();
    let mut often = nightly();
    often.every_hours = 5;
    for bad in [nowhere, often] {
        assert!(matches!(
            w.store.set_backups(&w.ctx, &to_folder(bad)).await,
            Err(StoreError::SettingRefused(_))
        ));
    }
    let mut no_secret = to_folder(nightly());
    no_secret.place = BackupPlace::S3(bucket("https://s3.example.org"));
    assert!(matches!(
        w.store.set_backups(&w.ctx, &no_secret).await,
        Err(StoreError::SettingRefused(_))
    ));
    assert_eq!(
        w.store.backup_status(&w.ctx).await.unwrap().schedule,
        nightly()
    );

    // A bucket is kept with its sealed secret, which a status never carries.
    let mut with_secret = no_secret.clone();
    with_secret.sealed_secret = Some(b"sealed by the server".to_vec());
    w.store.set_backups(&w.ctx, &with_secret).await.unwrap();
    let status = w.store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(
        status.place,
        BackupPlace::S3(bucket("https://s3.example.org"))
    );
    assert_eq!(
        w.store.backup_work().await.unwrap().sealed_secret,
        Some(b"sealed by the server".to_vec())
    );
    // The schedule changes without the secret given again, and so does the bucket's name.
    let mut weekly_kept = no_secret.clone();
    weekly_kept.schedule.keep_days = 30;
    w.store.set_backups(&w.ctx, &weekly_kept).await.unwrap();
    assert_eq!(
        w.store.backup_work().await.unwrap().sealed_secret,
        Some(b"sealed by the server".to_vec())
    );
    // Another service is never given requests signed with the secret kept for this one.
    let mut elsewhere = no_secret.clone();
    elsewhere.place = BackupPlace::S3(bucket("https://s3.example.com"));
    assert!(matches!(
        w.store.set_backups(&w.ctx, &elsewhere).await,
        Err(StoreError::SettingRefused(_))
    ));
    // Back to the folder, the secret is forgotten.
    w.store
        .set_backups(&w.ctx, &to_folder(nightly()))
        .await
        .unwrap();
    assert_eq!(w.store.backup_work().await.unwrap().sealed_secret, None);
    assert!(matches!(
        w.store.set_backups(&w.ctx, &no_secret).await,
        Err(StoreError::SettingRefused(_))
    ));

    w.store.ask_for_backup(&admin).await.unwrap();
    let actions = w.audit_actions(w.ctx.org()).await;
    assert_eq!(
        actions.iter().filter(|a| *a == "backups_changed").count(),
        4,
        "each change that was made is audited: {actions:?}"
    );
    assert!(actions.iter().any(|a| a == "backup_asked"));
}

#[tokio::test]
async fn a_backup_is_due_at_the_schedules_times_after_a_failure_and_when_asked() {
    let w: World = common::world().await;
    // Ten at night in Toronto on the 23rd, which is three in the morning of the 24th in UTC.
    let clock = Arc::new(SetClock::new(datetime!(2026-12-24 03:00 UTC)));
    let store = w
        .store
        .clone()
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>);

    store.backup_service_started().await.unwrap();
    assert_eq!(
        store.backup_status(&w.ctx).await.unwrap().service_seen_at,
        Some(clock.now())
    );
    // With no schedule nothing is due, until someone asks.
    assert_eq!(store.backup_work().await.unwrap().due, None);
    store.ask_for_backup(&w.ctx).await.unwrap();
    store.ask_for_backup(&w.ctx).await.unwrap();
    assert!(
        store
            .backup_status(&w.ctx)
            .await
            .unwrap()
            .asked_at
            .is_some()
    );
    assert_eq!(
        store.backup_work().await.unwrap().due,
        Some(BackupDue::Asked)
    );
    let began = store.backup_began().await.unwrap();
    let status = store.backup_status(&w.ctx).await.unwrap();
    assert_eq!((status.asked_at, status.running_since), (None, Some(began)));
    clock.advance(Duration::minutes(2));
    store
        .backup_finished(&BackupOutcome {
            due: BackupDue::Asked,
            place: "folder",
            started_at: began,
            result: Ok(("scribant-backup-20261224T030000.000Z".into(), 4096)),
        })
        .await
        .unwrap();
    let status = store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(status.running_since, None);
    let last = status.last.unwrap();
    assert!(last.good && last.asked);
    assert_eq!(last.bytes, Some(4096));
    assert_eq!(last.finished_at - last.started_at, Duration::minutes(2));
    assert_eq!(status.last_good.unwrap().name, last.name);
    assert_eq!(store.backup_work().await.unwrap().due, None);

    // A nightly schedule at three, Toronto's time: the one asked for at ten at night began
    // after yesterday's three, so nothing is due until tonight's.
    store
        .set_backups(&w.ctx, &to_folder(nightly()))
        .await
        .unwrap();
    assert_eq!(store.backup_work().await.unwrap().due, None);
    clock.set(datetime!(2026-12-24 07:59 UTC));
    assert_eq!(
        store.backup_work().await.unwrap().due,
        None,
        "three in UTC is not three in Toronto"
    );
    clock.set(datetime!(2026-12-24 08:00 UTC));
    assert_eq!(
        store.backup_work().await.unwrap().due,
        Some(BackupDue::Scheduled)
    );

    // It fails: not due again at once, due after an hour, and the newest good one stays.
    took(&store, BackupDue::Scheduled, Err("the disk is full".into())).await;
    let status = store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(
        status.last.unwrap().error.as_deref(),
        Some("the disk is full")
    );
    assert!(status.last_good.unwrap().asked);
    clock.advance(Duration::minutes(59));
    assert_eq!(store.backup_work().await.unwrap().due, None);
    clock.advance(Duration::minutes(1));
    assert_eq!(
        store.backup_work().await.unwrap().due,
        Some(BackupDue::Scheduled)
    );
    took(
        &store,
        BackupDue::Scheduled,
        Ok(("scribant-backup-20261224T090000.000Z".into(), 8192)),
    )
    .await;
    assert_eq!(store.backup_work().await.unwrap().due, None);
    clock.set(datetime!(2026-12-25 07:59 UTC));
    assert_eq!(store.backup_work().await.unwrap().due, None);
    clock.set(datetime!(2026-12-25 08:01 UTC));
    assert_eq!(
        store.backup_work().await.unwrap().due,
        Some(BackupDue::Scheduled)
    );

    // What the place holds, and why it could not be tidied, are kept for the console.
    store.backups_listed(Ok((2, 12_288))).await.unwrap();
    let kept = store.backup_status(&w.ctx).await.unwrap().kept.unwrap();
    assert_eq!((kept.count, kept.bytes), (2, 12_288));
    store
        .backups_listed(Err("the bucket refused the listing"))
        .await
        .unwrap();
    let status = store.backup_status(&w.ctx).await.unwrap();
    assert_eq!(
        status.place_error.as_deref(),
        Some("the bucket refused the listing")
    );
    assert_eq!(status.kept.map(|k| k.count), Some(2));

    // A service that starts again is taking nothing, whatever was left behind.
    store.backup_began().await.unwrap();
    store.backup_service_started().await.unwrap();
    assert_eq!(
        store.backup_status(&w.ctx).await.unwrap().running_since,
        None
    );
}
