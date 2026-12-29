//! The background job workers (spec 6.4, decision 0026).
//!
//! Each worker claims a due job, runs it, and marks it finished or failed. With nothing due, a
//! worker waits until the next job falls due, a new job is queued, or [`POLL`] passes, whichever
//! comes first. Any number of nodes may run workers against one database: `FOR UPDATE SKIP
//! LOCKED` and leases keep each job to one worker at a time. The store runs most jobs; the file
//! service runs its own (decision 0031), the mail sender sends mail going out (decision 0099),
//! and the pusher sends pushes to phones (decision 0144).

use std::sync::Arc;
use std::time::Duration;

use scribant_files::Files;
use scribant_plugin_host::PluginHost;
use scribant_store::{Job, JobKind, Store};

use crate::mail_out::Sender;
use crate::push_out::Pusher;
use time::OffsetDateTime;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;

/// How long a worker holds a job before another may take it over.
const LEASE: Duration = Duration::from_mins(5);

/// How long a job may run. Shorter than the lease, so that a job is stopped before another
/// worker can take it over.
const TIME_LIMIT: Duration = Duration::from_mins(4);

/// The longest a worker with nothing to do waits before looking again, in case a notification
/// was lost.
const POLL: Duration = Duration::from_secs(30);

/// How long a worker waits after the database fails before trying again.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// The running workers.
pub(crate) struct Workers {
    tasks: JoinSet<()>,
}

impl Workers {
    /// Starts `count` workers, which stop once `stopping` turns true. With a count of 0 this
    /// node runs no jobs.
    pub(crate) fn start(
        store: &Store,
        files: &Arc<Files>,
        apps: &Arc<PluginHost>,
        mail: Option<&Arc<Sender>>,
        push: Option<&Arc<Pusher>>,
        count: usize,
        stopping: &watch::Receiver<bool>,
    ) -> Self {
        let mut tasks = JoinSet::new();
        if count == 0 {
            return Self { tasks };
        }
        let wake = Arc::new(Notify::new());
        tasks.spawn(listen(store.clone(), Arc::clone(&wake), stopping.clone()));
        for _ in 0..count {
            tasks.spawn(work(
                store.clone(),
                Arc::clone(files),
                Arc::clone(apps),
                mail.map(Arc::clone),
                push.map(Arc::clone),
                Arc::clone(&wake),
                stopping.clone(),
            ));
        }
        tracing::info!(workers = count, "job workers started");
        Self { tasks }
    }

    /// Waits for the workers to stop. A job in progress finishes first.
    pub(crate) async fn stopped(mut self) {
        while let Some(done) = self.tasks.join_next().await {
            if let Err(error) = done {
                tracing::warn!(%error, "a job worker failed");
            }
        }
    }
}

/// Wakes the workers whenever a job is queued.
async fn listen(store: Store, wake: Arc<Notify>, mut stopping: watch::Receiver<bool>) {
    loop {
        let mut listener = match store.listen_jobs().await {
            Ok(listener) => listener,
            Err(error) => {
                tracing::warn!(%error, "could not listen for jobs");
                if sleep_or_stop(RETRY_AFTER, &mut stopping).await {
                    return;
                }
                continue;
            }
        };
        loop {
            tokio::select! {
                notified = listener.wait() => match notified {
                    Ok(()) => wake.notify_waiters(),
                    Err(error) => {
                        tracing::warn!(%error, "the job listener failed; listening again");
                        // Anything queued meanwhile was not notified.
                        wake.notify_waiters();
                        break;
                    }
                },
                _ = stopping.wait_for(|stop| *stop) => return,
            }
        }
    }
}

/// One worker.
async fn work(
    store: Store,
    files: Arc<Files>,
    apps: Arc<PluginHost>,
    mail: Option<Arc<Sender>>,
    push: Option<Arc<Pusher>>,
    wake: Arc<Notify>,
    mut stopping: watch::Receiver<bool>,
) {
    while !*stopping.borrow() {
        // Registered before looking, so that a job queued while looking is not missed.
        let woken = wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        match store.claim_job(LEASE).await {
            Ok(Some(job)) => {
                run(
                    &store,
                    &files,
                    &apps,
                    mail.as_deref(),
                    push.as_deref(),
                    &job,
                )
                .await;
            }
            Ok(None) => {
                let wait = match store.next_job_due().await {
                    Ok(due) => until(due, store.now()),
                    Err(error) => {
                        tracing::warn!(%error, "could not read the job queue");
                        RETRY_AFTER
                    }
                };
                tokio::select! {
                    () = &mut woken => {}
                    () = tokio::time::sleep(wait) => {}
                    _ = stopping.wait_for(|stop| *stop) => return,
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not claim a job");
                if sleep_or_stop(RETRY_AFTER, &mut stopping).await {
                    return;
                }
            }
        }
    }
}

/// How long to wait at `now` for a job due at `due`: no longer than [`POLL`].
fn until(due: Option<OffsetDateTime>, now: OffsetDateTime) -> Duration {
    due.map_or(POLL, |due| {
        let left = due - now;
        Duration::try_from(left).unwrap_or(Duration::ZERO).min(POLL)
    })
}

/// Runs a claimed job within its time limit, and records how it ended.
async fn run(
    store: &Store,
    files: &Files,
    apps: &PluginHost,
    mail: Option<&Sender>,
    push: Option<&Pusher>,
    job: &Job,
) {
    let running = async {
        if job.kind.is_for_files() {
            files.run_job(job).await.map_err(|e| e.to_string())
        } else if let (JobKind::SendMail { item, attempt }, Some(org)) = (&job.kind, job.org) {
            match mail {
                Some(mail) => mail.send(org, *item, *attempt).await,
                None => {
                    Err("mail cannot go out: set `[mail] hostname` or `[smtp] hostname`".into())
                }
            }
        } else if let (JobKind::Push(notification), Some(org)) = (&job.kind, job.org) {
            // An instance that sends no pushes has nothing to do.
            match push {
                Some(push) => push.send(org, *notification).await,
                None => Ok(()),
            }
        } else if job.kind.is_for_apps() {
            run_for_apps(store, apps, job).await
        } else {
            store.run_job(job).await.map_err(|e| e.to_string())
        }
    };
    let outcome = tokio::time::timeout(TIME_LIMIT, running).await;
    let recorded = match outcome {
        Ok(Ok(())) => store.finish_job(job).await,
        Ok(Err(error)) => store.fail_job(job, &error).await,
        Err(_) => {
            store
                .fail_job(job, &format!("ran longer than {}s", TIME_LIMIT.as_secs()))
                .await
        }
    };
    match recorded {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(job = %job.id, kind = job.kind.name(), "the job's lease ran out; another worker has it");
        }
        Err(error) => {
            tracing::warn!(job = %job.id, %error, "could not record how the job ended");
        }
    }
}

/// Runs a job that is the apps' (decision 0056): calls the app that owns an annotation that
/// fell due, if it is still as it was. A refusal from the app ends the job, which the app has
/// dealt with; a failure is tried again later.
async fn run_for_apps(store: &Store, apps: &PluginHost, job: &Job) -> Result<(), String> {
    let (
        JobKind::Due {
            annotation,
            version,
        },
        Some(org),
    ) = (&job.kind, job.org)
    else {
        return Err(format!("a `{}` job the apps cannot run", job.kind.name()));
    };
    let Some(due) = store
        .due_annotation(org, *annotation, *version)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    match apps.due(org, due).await {
        Ok(()) => Ok(()),
        Err(scribant_sdk::Error::Failed) => Err("the app failed; it is tried again".into()),
        Err(error) => {
            tracing::info!(%error, "an app ended what fell due with a refusal");
            Ok(())
        }
    }
}

/// Sleeps for `wait`, and returns true if the server began stopping meanwhile.
async fn sleep_or_stop(wait: Duration, stopping: &mut watch::Receiver<bool>) -> bool {
    let slept = tokio::select! {
        () = tokio::time::sleep(wait) => true,
        _ = stopping.wait_for(|stop| *stop) => false,
    };
    !slept || *stopping.borrow()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_waits_for_the_next_job_but_never_past_the_poll() {
        let now = OffsetDateTime::now_utc();
        assert_eq!(until(None, now), POLL);
        assert_eq!(
            until(Some(now - time::Duration::seconds(5)), now),
            Duration::ZERO
        );
        assert_eq!(until(Some(now + time::Duration::hours(1)), now), POLL);
        assert_eq!(
            until(Some(now + time::Duration::seconds(3)), now),
            Duration::from_secs(3)
        );
    }
}
