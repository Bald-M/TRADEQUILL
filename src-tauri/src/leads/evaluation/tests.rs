use super::*;
use crate::leads::{mark_candidate, record_search, CandidateStatus};
use crate::search::{SearchReport, SearchResult};
use crate::storage;

fn profile(country: &str, buyer: BuyerType) -> Criteria {
    Criteria {
        product: "vacuum flask".into(),
        country: country.into(),
        buyer_type: buyer,
        exclusions: vec![],
    }
}

fn evidence(title: &str, description: &str) -> Evidence {
    Evidence {
        title: title.into(),
        url: "https://alpha-trading.de/".into(),
        description: description.into(),
        retrieved_at: "2026-11-30T03:00:00Z".into(),
        query: "q".into(),
    }
}

fn status_of(a: &Assessment, d: Dimension) -> FindingStatus {
    a.findings.iter().find(|f| f.dimension == d).unwrap().status
}

fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    storage::initialize(dir.path().to_path_buf()).unwrap();
    dir
}

fn saved_lead(dir: &std::path::Path, results: Vec<(&str, &str, &str)>) -> i64 {
    let view = record_search(
        dir.to_path_buf(),
        profile("DE", BuyerType::Importer),
        "\"vacuum flask\" importer Germany".into(),
        SearchReport {
            results: results
                .into_iter()
                .map(|(title, url, description)| SearchResult {
                    title: title.into(),
                    url: url.into(),
                    description: description.into(),
                })
                .collect(),
            omitted_results: 0,
            retrieved_at: "2026-11-30T03:00:00Z".into(),
        },
    )
    .unwrap();
    let domain = view.groups[0].domain.clone();
    mark_candidate(dir.to_path_buf(), view.id, domain, CandidateStatus::Saved)
        .unwrap()
        .id
}

fn count(dir: &std::path::Path, table: &str) -> i64 {
    storage::open(dir.to_path_buf())
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn full_evidence_grades_a_with_citations_and_recomputable_scores() {
    let a = assess(
        &profile("DE", BuyerType::Importer),
        "alpha-trading.de",
        &[evidence(
            "Alpha Trading GmbH – Importer",
            "We import stainless vacuum flasks for retailers in Germany.",
        )],
    );
    assert_eq!(a.rule_version, RULE_VERSION);
    assert!(
        a.findings
            .iter()
            .all(|f| f.status == FindingStatus::Matched),
        "{a:?}"
    );
    assert_eq!(
        (a.match_score, a.evidence_score, a.grade),
        (100, 100, Grade::A)
    );
    let product = &a.findings[0];
    assert_eq!(product.citations[0].url, "https://alpha-trading.de/");
    assert_eq!(product.citations[0].retrieved_at, "2026-11-30T03:00:00Z");
    assert!(product.citations[0]
        .excerpt
        .to_lowercase()
        .contains("vacuum"));
    // Scores are the weight sums the rule set publishes.
    let total: u32 = rules().weights.iter().map(|(_, _, w)| w).sum();
    assert_eq!(total, 100);
}

#[test]
fn missing_evidence_is_unknown_not_a_mismatch() {
    let a = assess(
        &profile("DE", BuyerType::Importer),
        "beta.com",
        &[evidence("Beta", "")],
    );
    assert_eq!(status_of(&a, Dimension::Product), FindingStatus::Unknown);
    assert_eq!(status_of(&a, Dimension::Market), FindingStatus::Unknown);
    assert_eq!(status_of(&a, Dimension::BuyerType), FindingStatus::Unknown);
    assert_eq!(status_of(&a, Dimension::Verifiable), FindingStatus::Unknown);
    assert_eq!((a.match_score, a.evidence_score), (0, 0));
    assert_eq!(
        a.grade,
        Grade::NeedsVerification,
        "low evidence is not grade C"
    );
    assert_eq!(a.next_steps.len(), 4);
    assert!(a.conflicts.is_empty());
}

#[test]
fn partial_evidence_scores_by_weight_and_conflicts_are_listed() {
    // Product (40) and website (10) matched; market and buyer unknown → 50 / 50 → B.
    let a = assess(
        &profile("DE", BuyerType::Importer),
        "alpha.com",
        &[evidence("Alpha flasks", "Vacuum flask range")],
    );
    assert_eq!(
        (a.match_score, a.evidence_score, a.grade),
        (50, 50, Grade::B)
    );

    // A French site with no mention of Germany contradicts the target market.
    let a = assess(
        &profile("DE", BuyerType::Importer),
        "alpha.fr",
        &[evidence("Alpha importer", "Vacuum flask importer")],
    );
    assert_eq!(status_of(&a, Dimension::Market), FindingStatus::Conflict);
    assert_eq!(a.conflicts.len(), 1);
    assert!(a.conflicts[0].contains("France"));
    assert_eq!(a.grade, Grade::C, "a conflict caps the grade");
}

#[test]
fn unset_profile_conditions_are_left_out_of_the_weights() {
    let a = assess(
        &profile("", BuyerType::Any),
        "alpha.com",
        &[evidence("Alpha", "Vacuum flask maker")],
    );
    assert_eq!(
        status_of(&a, Dimension::Market),
        FindingStatus::NotApplicable
    );
    assert_eq!(
        status_of(&a, Dimension::BuyerType),
        FindingStatus::NotApplicable
    );
    // Only product (40) and website (10) count: both matched → 100.
    assert_eq!(
        (a.match_score, a.evidence_score, a.grade),
        (100, 100, Grade::A)
    );
}

#[test]
fn evaluation_is_saved_marked_stale_on_new_evidence_and_keeps_human_review() {
    let dir = setup();
    let id = saved_lead(
        dir.path(),
        vec![(
            "Alpha Trading",
            "https://alpha-trading.de/",
            "Vacuum flask importer",
        )],
    );
    assert_eq!(
        default_profile(dir.path().to_path_buf(), id).unwrap(),
        Some(profile("DE", BuyerType::Importer))
    );
    let first = evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    let saved = first.evaluation.unwrap();
    assert!(!saved.stale);
    assert_eq!(saved.assessment.grade, Grade::A);

    assert!(save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::High,
            reason: " ".into(),
            note: String::new(),
        },
    )
    .unwrap_err()
    .contains("调整理由"));
    save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::Low,
            reason: "展会已接触过".into(),
            note: "人工备注".into(),
        },
    )
    .unwrap();

    // New evidence for the same site makes the old evaluation stale.
    saved_lead(
        dir.path(),
        vec![(
            "Alpha catalogue",
            "https://alpha-trading.de/catalogue",
            "Catalogue",
        )],
    );
    let listed = list_reviews(dir.path().to_path_buf()).unwrap();
    assert!(listed[0].evaluation.as_ref().unwrap().stale);

    // Re-evaluating replaces the rule result but never the human decision.
    let again = evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    assert!(!again.evaluation.unwrap().stale);
    let review = again.review.unwrap();
    assert_eq!(review.priority, Priority::Low);
    assert_eq!(review.note, "人工备注");
}

#[test]
fn preview_proposes_honest_fields_and_writes_nothing() {
    let dir = setup();
    storage::save_customer(
        dir.path().to_path_buf(),
        storage::CustomerInput {
            id: None,
            name: "Hans".into(),
            company: "Alpha Trading GmbH".into(),
            email: "hans@alpha-trading.de".into(),
            phone: String::new(),
            country: String::new(),
            source: String::new(),
            notes: String::new(),
        },
    )
    .unwrap();
    let id = saved_lead(
        dir.path(),
        vec![("Alpha Trading", "https://alpha-trading.de/", "Importer")],
    );
    evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    let preview = preview_conversion(dir.path().to_path_buf(), id).unwrap();
    assert_eq!(preview.draft.name, UNKNOWN_CONTACT);
    assert_eq!(preview.draft.company, "Alpha Trading");
    assert_eq!(preview.draft.country, "Germany");
    assert!(preview.draft.email.is_empty() && preview.draft.phone.is_empty());
    assert!(preview.draft.notes.contains("alpha-trading.de"));
    assert_eq!(preview.duplicates.len(), 1);
    assert_eq!(count(dir.path(), "customers"), 1);
    assert_eq!(count(dir.path(), "lead_customer_links"), 0);
}

#[test]
fn converting_creates_once_links_explicitly_and_never_writes_partially() {
    let dir = setup();
    let id = saved_lead(
        dir.path(),
        vec![("Alpha Trading", "https://alpha-trading.de/", "Importer")],
    );
    let draft = preview_conversion(dir.path().to_path_buf(), id)
        .unwrap()
        .draft;

    // Invalid fields: nothing is written at all.
    let mut bad = storage::CustomerInput { ..draft };
    bad.name = " ".into();
    assert!(convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Create { customer: bad }
    )
    .is_err());
    assert_eq!(count(dir.path(), "customers"), 0);
    assert_eq!(count(dir.path(), "lead_customer_links"), 0);
    assert!(convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Link { customer_id: 999 }
    )
    .unwrap_err()
    .contains("不存在"));
    assert_eq!(count(dir.path(), "lead_customer_links"), 0);

    let draft = preview_conversion(dir.path().to_path_buf(), id)
        .unwrap()
        .draft;
    let created = convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Create { customer: draft },
    )
    .unwrap();
    let link = created.link.unwrap();
    assert_eq!(link.mode, LinkMode::Created);
    assert!(link.customer_name.contains("联系人未知"));

    // A repeated click returns the same link and never creates a second customer.
    let draft = preview_conversion(dir.path().to_path_buf(), id)
        .unwrap()
        .draft;
    let again = convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Create { customer: draft },
    )
    .unwrap();
    assert_eq!(again.link.unwrap().customer_id, link.customer_id);
    assert_eq!(count(dir.path(), "customers"), 1);
    // No inquiry, follow-up or message is invented.
    assert_eq!(count(dir.path(), "inquiries"), 0);
    assert_eq!(count(dir.path(), "follow_up_tasks"), 0);

    // Linking an existing customer does not modify that customer.
    let other = saved_lead(dir.path(), vec![("Beta", "https://beta.de/", "Importer")]);
    let before: String = storage::open(dir.path().to_path_buf())
        .unwrap()
        .query_row(
            "SELECT updated_at FROM customers WHERE id=?1",
            [link.customer_id],
            |r| r.get(0),
        )
        .unwrap();
    let linked = convert(
        dir.path().to_path_buf(),
        other,
        ConvertInput::Link {
            customer_id: link.customer_id,
        },
    )
    .unwrap();
    assert_eq!(linked.link.unwrap().mode, LinkMode::Linked);
    let after: String = storage::open(dir.path().to_path_buf())
        .unwrap()
        .query_row(
            "SELECT updated_at FROM customers WHERE id=?1",
            [link.customer_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(count(dir.path(), "customers"), 1);
}

#[test]
fn schema_eight_upgrades_to_nine_and_keeps_leads() {
    let dir = setup();
    saved_lead(dir.path(), vec![("Alpha", "https://alpha.de/", "x")]);
    let db = dir.path().join("tradequill.sqlite3");
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "DROP TABLE lead_customer_links; DROP TABLE lead_reviews; DROP TABLE lead_evaluations;
             PRAGMA user_version = 8;",
        )
        .unwrap();
    }
    storage::initialize(dir.path().to_path_buf()).unwrap();
    let conn = Connection::open(&db).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 9);
    assert_eq!(count(dir.path(), "lead_candidates"), 1);
    assert_eq!(count(dir.path(), "lead_evaluations"), 0);
}
