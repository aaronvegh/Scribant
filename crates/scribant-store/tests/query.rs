//! Queries over indexed fields (spec 7.3, decision 0029): filters, order, pages, and results
//! only the reader may view.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_model::{
    FieldName, Filter, LinkType, ObjectId, Order, OrderBy, Query, QueryPage, RoleName, TypeName,
};
use scribant_store::{PermissionContext, StoreError};
use serde_json::{Value, json};

fn note() -> TypeName {
    "test.note".parse().unwrap()
}

fn field(name: &str) -> FieldName {
    name.parse().unwrap()
}

fn by_priority(descending: bool) -> Query {
    let mut q = Query::new(note());
    q.order = Order {
        by: OrderBy::Field(field("priority")),
        descending,
    };
    q
}

/// Every page of `query`, followed to the end, as the notes' priorities and ids.
async fn all_pages(w: &World, ctx: &PermissionContext, mut query: Query) -> Vec<ObjectId> {
    let mut out = Vec::new();
    loop {
        let QueryPage { items, next } = w.store.query(ctx, &query).await.unwrap();
        assert!(items.len() <= query.limit as usize);
        out.extend(items.iter().map(|o| o.id));
        match next {
            Some(cursor) => query.after = Some(cursor),
            None => return out,
        }
    }
}

fn priority(w: &[(ObjectId, Value)], id: ObjectId) -> i64 {
    w.iter().find(|(i, _)| *i == id).unwrap().1["priority"]
        .as_i64()
        .unwrap_or(0)
}

#[tokio::test]
async fn queries_filter_order_and_page_what_the_reader_may_view() {
    let w = world().await;
    let open = w.new_box(w.space, "Open").await;
    let closed = w.new_box(w.space, "Closed").await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    w.store
        .grant(&w.ctx, open.id, bob, &viewer, None, None)
        .await
        .unwrap();
    let bob = w.ctx_as(bob);

    // Twelve notes in each box, priorities 1 to 5, some with a due date, two without a
    // priority.
    let mut notes: Vec<(ObjectId, Value, bool)> = Vec::new();
    for (i, parent) in (0..24).map(|i| (i, if i % 2 == 0 { open.id } else { closed.id })) {
        let body = if i % 12 == 11 {
            json!({})
        } else {
            json!({ "priority": i % 5 + 1, "due": format!("2026-12-{:02}", i + 1) })
        };
        let n = w.new_note(parent, body.clone()).await;
        notes.push((n.id, body, parent == open.id));
    }
    let bodies: Vec<(ObjectId, Value)> = notes.iter().map(|(i, b, _)| (*i, b.clone())).collect();

    // Ada sees all 24, newest first, in pages of 5.
    let mut q = Query::new(note());
    q.limit = 5;
    let ids = all_pages(&w, &w.ctx, q).await;
    let mut expected: Vec<ObjectId> = notes.iter().map(|(i, _, _)| *i).collect();
    expected.reverse();
    assert_eq!(ids, expected);

    // Bob sees only the twelve in the box he can view, in pages of 4.
    let mut q = Query::new(note());
    q.limit = 4;
    let ids = all_pages(&w, &bob, q).await;
    let mut his: Vec<ObjectId> = notes.iter().filter(|n| n.2).map(|n| n.0).collect();
    his.reverse();
    assert_eq!(ids, his);

    // Ordered by priority, ascending then descending, with ties by id; notes without one are
    // left out.
    for descending in [false, true] {
        let mut q = by_priority(descending);
        q.limit = 3;
        let ids = all_pages(&w, &w.ctx, q).await;
        let mut want: Vec<(i64, ObjectId)> = bodies
            .iter()
            .filter(|(_, b)| b.get("priority").is_some())
            .map(|(i, _)| (priority(&bodies, *i), *i))
            .collect();
        want.sort();
        if descending {
            want.reverse();
        }
        assert_eq!(ids, want.iter().map(|(_, i)| *i).collect::<Vec<_>>());
    }

    // Filters.
    let count = |q: Query| {
        let w = &w;
        async move { all_pages(w, &w.ctx, q).await.len() }
    };
    let n = |f: Filter| Query::new(note()).filter(f);
    assert_eq!(
        count(n(Filter::Equals {
            field: field("priority"),
            value: json!(3)
        }))
        .await,
        bodies.iter().filter(|(_, b)| b["priority"] == 3).count()
    );
    assert_eq!(
        count(n(Filter::In {
            field: field("priority"),
            values: vec![json!(1), json!(2)]
        }))
        .await,
        bodies
            .iter()
            .filter(|(_, b)| b["priority"] == 1 || b["priority"] == 2)
            .count()
    );
    assert_eq!(
        count(n(Filter::Range {
            field: field("due"),
            min: Some(json!("2026-12-05")),
            max: Some(json!("2026-12-10")),
        }))
        .await,
        6
    );
    assert_eq!(count(n(Filter::Inside(open.id))).await, 12);
    assert_eq!(count(n(Filter::Inside(w.space))).await, 24);
    assert_eq!(count(n(Filter::Owner(w.ctx.actor()))).await, 24);
    assert_eq!(count(n(Filter::Owner(bob.actor()))).await, 0);
    assert_eq!(count(n(Filter::Lifecycle("draft".into()))).await, 24);
    let boxes = Query::new("test.box".parse().unwrap()).filter(Filter::Prefix {
        field: field("name"),
        prefix: "Op".into(),
    });
    assert_eq!(all_pages(&w, &w.ctx, boxes).await, vec![open.id]);
    // Several filters combine.
    let q = n(Filter::Inside(open.id)).filter(Filter::Range {
        field: field("priority"),
        min: Some(json!(4)),
        max: None,
    });
    assert_eq!(
        count(q).await,
        notes
            .iter()
            .filter(|(_, b, in_open)| *in_open && b["priority"].as_i64().unwrap_or(0) >= 4)
            .count()
    );

    // Linked to: only through a target the reader can view.
    let (first, second) = (notes[0].0, notes[2].0);
    w.store
        .link(&w.ctx, first, second, LinkType::References)
        .await
        .unwrap();
    let linked = n(Filter::LinksTo {
        target: second,
        link_type: Some(LinkType::References),
    });
    assert_eq!(all_pages(&w, &bob, linked).await, vec![first]);
    let any = n(Filter::LinksTo {
        target: second,
        link_type: Some(LinkType::ReplyTo),
    });
    assert!(all_pages(&w, &bob, any).await.is_empty());
    let hidden = notes[1].0;
    assert!(matches!(
        w.store
            .query(
                &bob,
                &n(Filter::LinksTo {
                    target: hidden,
                    link_type: None
                })
            )
            .await,
        Err(StoreError::NotFound(_))
    ));

    // Trashed notes only when asked for.
    let trashed = w.store.get(&w.ctx, first).await.unwrap();
    w.store.trash(&w.ctx, first, trashed.version).await.unwrap();
    assert_eq!(count(n(Filter::Inside(open.id))).await, 11);
    let mut q = n(Filter::Inside(open.id));
    q.include_trashed = true;
    assert_eq!(count(q).await, 12);

    // Refused: unindexed and unknown fields, wrong values, bad pages and cursors.
    for (q, why) in [
        (
            n(Filter::Equals {
                field: field("text"),
                value: json!("x"),
            }),
            "an unindexed field",
        ),
        (
            n(Filter::Equals {
                field: field("colour"),
                value: json!("x"),
            }),
            "an unknown field",
        ),
        (
            n(Filter::Equals {
                field: field("priority"),
                value: json!("high"),
            }),
            "a wrong value",
        ),
        (
            n(Filter::Equals {
                field: field("due"),
                value: json!("soon"),
            }),
            "a bad date",
        ),
        (
            n(Filter::In {
                field: field("priority"),
                values: vec![],
            }),
            "an empty set",
        ),
        (
            n(Filter::Range {
                field: field("priority"),
                min: None,
                max: None,
            }),
            "an open range",
        ),
        (
            n(Filter::Prefix {
                field: field("priority"),
                prefix: "1".into(),
            }),
            "a prefix of a number",
        ),
    ] {
        assert!(
            matches!(
                w.store.query(&w.ctx, &q).await,
                Err(StoreError::QueryRefused(_))
            ),
            "accepted {why}"
        );
    }
    let mut q = Query::new(note());
    q.limit = 501;
    assert!(matches!(
        w.store.query(&w.ctx, &q).await,
        Err(StoreError::QueryRefused(_))
    ));
    q.limit = 10;
    q.after = Some(scribant_model::QueryCursor("not a cursor".into()));
    assert!(matches!(
        w.store.query(&w.ctx, &q).await,
        Err(StoreError::QueryRefused(_))
    ));
    let unknown = Query::new("test.nothing".parse().unwrap());
    assert!(matches!(
        w.store.query(&w.ctx, &unknown).await,
        Err(StoreError::UnknownType(_))
    ));
}
