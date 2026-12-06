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

/// A source the user added from the given page.
fn at(url: &str, title: &str, description: &str) -> Evidence {
    Evidence {
        title: title.into(),
        url: url.into(),
        description: description.into(),
        retrieved_at: "2026-11-30".into(),
        query: String::new(),
        manual: true,
    }
}

fn evidence(title: &str, description: &str) -> Evidence {
    at("https://alpha-trading.de/", title, description)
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
    let group = &view.groups[0];
    let id = mark_candidate(
        dir.to_path_buf(),
        view.id,
        group.domain.clone(),
        CandidateStatus::Saved,
        Some(group.results[0].title.clone()),
    )
    .unwrap()
    .id;
    // What the user then verified on each page and entered by hand.
    for result in &group.results {
        add_source(
            dir.to_path_buf(),
            id,
            ManualSourceInput {
                title: result.title.clone(),
                url: result.url.clone(),
                excerpt: result.description.clone(),
                observed_on: "2026-11-30".into(),
            },
        )
        .unwrap();
    }
    id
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
    assert_eq!(product.citations[0].retrieved_at, "2026-11-30");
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
        &[at(
            "https://alpha.com/",
            "Alpha flasks",
            "Vacuum flask range",
        )],
    );
    assert_eq!(
        (a.match_score, a.evidence_score, a.grade),
        (50, 50, Grade::B)
    );

    // A French site with no mention of Germany contradicts the target market.
    let a = assess(
        &profile("DE", BuyerType::Importer),
        "alpha.fr",
        &[at(
            "https://alpha.fr/",
            "Alpha importer",
            "Vacuum flask importer",
        )],
    );
    assert_eq!(status_of(&a, Dimension::Market), FindingStatus::Conflict);
    assert_eq!(a.conflicts.len(), 1);
    assert!(a.conflicts[0].contains("France"));
    // The domain itself is cited; the conflict earns no match weight but is not a verdict.
    let market = &a.findings[1];
    assert_eq!(market.citations[0].excerpt, "网站域名：alpha.fr");
    assert_eq!((a.match_score, a.evidence_score), (75, 100));
}

#[test]
fn unset_profile_conditions_are_left_out_of_the_weights() {
    let a = assess(
        &profile("", BuyerType::Any),
        "alpha.com",
        &[at("https://alpha.com/", "Alpha", "Vacuum flask maker")],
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
        crate::storage::drop_ops_tables(&conn);
        conn.execute_batch(
            "DROP TABLE competitor_pages; DROP TABLE competitor_searches; DROP TABLE lead_briefs; DROP TABLE lead_customer_links; DROP TABLE lead_reviews; DROP TABLE lead_evaluations;
             PRAGMA user_version = 8;",
        )
        .unwrap();
    }
    storage::initialize(dir.path().to_path_buf()).unwrap();
    let conn = Connection::open(&db).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 14);
    assert_eq!(count(dir.path(), "lead_candidates"), 1);
    assert_eq!(count(dir.path(), "lead_evaluations"), 0);
}

#[test]
fn matching_uses_whole_words_plurals_and_uk_domains() {
    let gb = assess(
        &Criteria {
            product: "water bottles".into(),
            country: "GB".into(),
            buyer_type: BuyerType::Retailer,
            exclusions: vec![],
        },
        "brit-supplies.co.uk",
        &[evidence(
            "Brit Supplies",
            "Water bottle range. Shop now online store",
        )],
    );
    assert_eq!(status_of(&gb, Dimension::Product), FindingStatus::Matched);
    assert_eq!(status_of(&gb, Dimension::Market), FindingStatus::Matched);
    // "shop"/"store" alone do not make a site a retailer.
    assert_eq!(status_of(&gb, Dimension::BuyerType), FindingStatus::Unknown);

    let indiana = assess(
        &profile("IN", BuyerType::Any),
        "example.com",
        &[evidence("Flask Co", "Vacuum flask supplier in Indiana")],
    );
    assert_eq!(
        status_of(&indiana, Dimension::Market),
        FindingStatus::Unknown
    );

    // Excerpts stay correct even when lowercasing changes byte lengths.
    let tricky = assess(
        &profile("", BuyerType::Any),
        "example.com",
        &[evidence("İstanbul ẞtore", "Vacuum flask supplier")],
    );
    assert!(tricky.findings[0].citations[0].excerpt.contains("Vacuum"));
}

#[test]
fn stale_rule_versions_and_unreadable_records_do_not_break_the_pool() {
    let dir = setup();
    let id = saved_lead(
        dir.path(),
        vec![(
            "Alpha",
            "https://alpha-trading.de/",
            "Vacuum flask importer",
        )],
    );
    evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    let conn = storage::open(dir.path().to_path_buf()).unwrap();
    conn.execute(
        "UPDATE lead_evaluations SET rule_version='lead-rules-v0'",
        [],
    )
    .unwrap();
    assert!(
        list_reviews(dir.path().to_path_buf()).unwrap()[0]
            .evaluation
            .as_ref()
            .unwrap()
            .stale
    );
    save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::High,
            reason: "保留理由".into(),
            note: "保留人工备注".into(),
        },
    )
    .unwrap();
    let valid_result: String = conn
        .query_row(
            "SELECT result FROM lead_evaluations WHERE candidate_id=?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    conn.execute("UPDATE lead_evaluations SET result='{\"old\":true}'", [])
        .unwrap();
    let listed = list_reviews(dir.path().to_path_buf()).unwrap();
    assert!(
        listed[0].evaluation.is_none(),
        "the unreadable record has no usable assessment"
    );
    assert!(listed[0]
        .evaluation_error
        .as_ref()
        .unwrap()
        .contains("无法读取"));
    assert_eq!(listed[0].review.as_ref().unwrap().note, "保留人工备注");
    conn.execute(
        "UPDATE lead_evaluations SET result=?1,profile='{}'",
        [valid_result],
    )
    .unwrap();
    assert!(list_reviews(dir.path().to_path_buf()).unwrap()[0]
        .evaluation_error
        .is_some());
    let repaired = evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    assert!(repaired.evaluation.is_some());
    assert!(repaired.evaluation_error.is_none());
    assert_eq!(repaired.review.unwrap().note, "保留人工备注");
}

#[test]
fn ignored_leads_and_conflicting_conversions_are_refused() {
    let dir = setup();
    let id = saved_lead(dir.path(), vec![("Alpha", "https://alpha.de/", "Importer")]);
    let draft = preview_conversion(dir.path().to_path_buf(), id)
        .unwrap()
        .draft;
    let created = convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Create { customer: draft },
    )
    .unwrap();
    let customer = created.link.unwrap().customer_id;
    let other_customer = {
        let conn = storage::open(dir.path().to_path_buf()).unwrap();
        conn.execute("INSERT INTO customers(name) VALUES('Other')", [])
            .unwrap();
        conn.last_insert_rowid()
    };
    let error = convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Link {
            customer_id: other_customer,
        },
    )
    .unwrap_err();
    assert!(error.contains("已关联客户"), "{error}");
    assert_eq!(
        convert(
            dir.path().to_path_buf(),
            id,
            ConvertInput::Link {
                customer_id: customer
            }
        )
        .unwrap()
        .link
        .unwrap()
        .customer_id,
        customer
    );

    let ignored = saved_lead(dir.path(), vec![("Beta", "https://beta.de/", "Importer")]);
    crate::leads::set_candidate_status(
        dir.path().to_path_buf(),
        ignored,
        CandidateStatus::Ignored,
        None,
    )
    .unwrap();
    assert!(evaluate(
        dir.path().to_path_buf(),
        ignored,
        profile("DE", BuyerType::Any)
    )
    .unwrap_err()
    .contains("已忽略"));
    assert!(convert(
        dir.path().to_path_buf(),
        ignored,
        ConvertInput::Link {
            customer_id: customer
        }
    )
    .unwrap_err()
    .contains("已忽略"));
}

#[test]
fn a_failure_after_creating_the_customer_rolls_everything_back() {
    let dir = setup();
    let id = saved_lead(dir.path(), vec![("Alpha", "https://alpha.de/", "Importer")]);
    storage::open(dir.path().to_path_buf())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER fail_link BEFORE INSERT ON lead_customer_links
             BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;",
        )
        .unwrap();
    let draft = preview_conversion(dir.path().to_path_buf(), id)
        .unwrap()
        .draft;
    assert!(convert(
        dir.path().to_path_buf(),
        id,
        ConvertInput::Create { customer: draft }
    )
    .is_err());
    assert_eq!(
        count(dir.path(), "customers"),
        0,
        "the customer insert was rolled back"
    );
    assert_eq!(count(dir.path(), "lead_customer_links"), 0);
}

#[test]
fn reviews_validate_input_and_profiles_may_be_missing() {
    let dir = setup();
    let id = saved_lead(dir.path(), vec![("Alpha", "https://alpha.de/", "Importer")]);
    assert!(save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::Normal,
            reason: String::new(),
            note: "x".repeat(2001),
        },
    )
    .is_err());
    assert!(save_review(
        dir.path().to_path_buf(),
        999,
        ReviewInput {
            priority: Priority::Normal,
            reason: String::new(),
            note: String::new(),
        },
    )
    .is_err());
    // Without a stored search target the user fills the profile.
    storage::open(dir.path().to_path_buf())
        .unwrap()
        .execute("UPDATE lead_candidates SET search_profile=NULL", [])
        .unwrap();
    assert_eq!(default_profile(dir.path().to_path_buf(), id).unwrap(), None);
}

#[test]
fn brief_context_follows_the_current_evaluation_and_leaves_scores_and_review_out() {
    let dir = setup();
    let id = saved_lead(
        dir.path(),
        vec![(
            "Alpha Trading",
            "https://alpha-trading.de/",
            "Vacuum flask importer",
        )],
    );
    assert!(prepare_brief(dir.path().to_path_buf(), id, "x")
        .unwrap_err()
        .contains("还没有评估"));
    let evaluated = evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap()
    .evaluation
    .unwrap();
    save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::High,
            reason: "私密理由".into(),
            note: "私密备注".into(),
        },
    )
    .unwrap();

    let context = prepare_brief(dir.path().to_path_buf(), id, &evaluated.evaluated_at).unwrap();
    assert_eq!(context.lead, "Alpha Trading");
    assert_eq!(context.product, "vacuum flask");
    assert_eq!(context.sources.len(), 1);
    assert_eq!(context.sources[0].description, "Vacuum flask importer");
    let sent = serde_json::to_string(&context).unwrap();
    for absent in [
        "私密理由",
        "私密备注",
        "matchScore",
        "evidenceScore",
        "grade",
        "weight",
    ] {
        assert!(!sent.contains(absent), "{absent} must not be sent");
    }

    // A different evaluation time, or new evidence, refuses.
    assert!(
        prepare_brief(dir.path().to_path_buf(), id, "2000-01-01T00:00:00Z")
            .unwrap_err()
            .contains("已变化")
    );
    saved_lead(
        dir.path(),
        vec![(
            "Alpha catalogue",
            "https://alpha-trading.de/catalogue",
            "Catalogue",
        )],
    );
    assert!(
        prepare_brief(dir.path().to_path_buf(), id, &evaluated.evaluated_at)
            .unwrap_err()
            .contains("已变化")
    );
}

#[test]
fn snippets_are_sent_as_plain_text() {
    assert_eq!(
        plain_text("We are a <strong>wholesale</strong> distributor of <b>vacuum flasks</b> &amp; jugs. It&#x27;s   fine"),
        "We are a wholesale distributor of vacuum flasks & jugs. It's fine"
    );
    assert_eq!(
        plain_text("MOQ <100 pcs, importer of LED"),
        "MOQ <100 pcs, importer of LED"
    );
    assert_eq!(plain_text("&amp;lt;b&amp;gt;"), "&lt;b&gt;");
}

#[test]
fn adopted_briefs_are_kept_apart_from_the_note_and_show_edits_and_outdated_evaluations() {
    let dir = setup();
    let id = saved_lead(
        dir.path(),
        vec![(
            "Alpha Trading",
            "https://alpha-trading.de/",
            "Vacuum flask importer",
        )],
    );
    let evaluated = evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap()
    .evaluation
    .unwrap();
    let generation = crate::ai::generation::Metadata {
        provider: crate::ai::Provider::Deepseek,
        model: "synthetic-model".into(),
        reported_model: None,
        endpoint: "https://api.deepseek.com".into(),
        generated_at: "2026-12-02T00:00:00Z".into(),
        input_tokens: None,
        output_tokens: None,
    };
    let body = "建议核实：\n- 确认是否进口真空保温瓶。";
    let input = |text: &str| BriefInput {
        body: text.into(),
        generation: generation.clone(),
        evaluated_at: evaluated.evaluated_at.clone(),
        adopted_digest: Some(brief_digest(body)),
    };
    let saved = save_brief(dir.path().to_path_buf(), id, input(body)).unwrap();
    let brief = saved.brief.unwrap();
    assert_eq!(brief.body, body);
    assert!(!brief.edited && !brief.outdated);
    // The human note is untouched.
    assert!(saved.review.is_none());

    // Saving edits keeps the digest of what was adopted, so the edit shows.
    let edited = save_brief(
        dir.path().to_path_buf(),
        id,
        BriefInput {
            adopted_digest: None,
            ..input("人工改过的要点")
        },
    )
    .unwrap();
    assert!(edited.brief.unwrap().edited);

    // Re-evaluating makes the brief outdated without changing it.
    std::thread::sleep(std::time::Duration::from_millis(5));
    evaluate(
        dir.path().to_path_buf(),
        id,
        profile("DE", BuyerType::Importer),
    )
    .unwrap();
    let listed = list_reviews(dir.path().to_path_buf()).unwrap();
    let brief = listed[0].brief.as_ref().unwrap();
    assert!(brief.outdated);
    assert_eq!(brief.body, "人工改过的要点");

    assert!(save_brief(dir.path().to_path_buf(), id, input(" ")).is_err());
    assert!(save_brief(dir.path().to_path_buf(), id, input(&"长".repeat(3001))).is_err());
    let cleared = clear_brief(dir.path().to_path_buf(), id).unwrap();
    assert!(cleared.brief.is_none());
}

#[test]
fn schema_nine_upgrades_to_ten_and_keeps_reviews() {
    let dir = setup();
    let id = saved_lead(dir.path(), vec![("Alpha", "https://alpha.de/", "x")]);
    save_review(
        dir.path().to_path_buf(),
        id,
        ReviewInput {
            priority: Priority::Normal,
            reason: String::new(),
            note: "保留".into(),
        },
    )
    .unwrap();
    let db = dir.path().join("tradequill.sqlite3");
    {
        let conn = Connection::open(&db).unwrap();
        crate::storage::drop_ops_tables(&conn);
        conn.execute_batch(
            "DROP TABLE competitor_pages; DROP TABLE competitor_searches; DROP TABLE lead_briefs; PRAGMA user_version = 9;",
        )
        .unwrap();
    }
    storage::initialize(dir.path().to_path_buf()).unwrap();
    storage::initialize(dir.path().to_path_buf()).unwrap();
    let conn = Connection::open(&db).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 14);
    assert_eq!(count(dir.path(), "lead_reviews"), 1);
    assert_eq!(count(dir.path(), "lead_briefs"), 0);
}

fn manual(title: &str, excerpt: &str) -> ManualSourceInput {
    ManualSourceInput {
        title: title.into(),
        url: "https://fair.example/exhibitors/alpha".into(),
        excerpt: excerpt.into(),
        observed_on: "2026-11-29".into(),
    }
}

#[test]
fn manual_sources_support_findings_expire_evaluations_and_can_be_removed() {
    let dir = setup();
    let path = dir.path().to_path_buf();
    let id = saved_lead(&path, vec![("Alpha", "https://alpha.com/", "Company page")]);
    let conditions = profile("DE", BuyerType::Importer);
    let before = evaluate(path.clone(), id, conditions.clone())
        .unwrap()
        .evaluation
        .unwrap();
    assert_eq!(before.assessment.grade, Grade::NeedsVerification);

    let change = add_source(
        path.clone(),
        id,
        manual("Fair list", "Importer of vacuum flasks, Germany"),
    )
    .unwrap();
    assert!(change.review.evaluation.unwrap().stale);
    assert_eq!(change.candidate.manual_sources.len(), 2);
    assert!(add_source(
        path.clone(),
        id,
        manual("Fair list", "Importer of vacuum flasks, Germany"),
    )
    .unwrap_err()
    .contains("已经补充过"));

    let after = evaluate(path.clone(), id, conditions.clone())
        .unwrap()
        .evaluation
        .unwrap();
    assert_eq!(after.assessment.grade, Grade::A);
    for finding in &after.assessment.findings[..3] {
        assert!(finding.citations[0].manual, "{finding:?}");
        assert!(finding.explanation.starts_with("人工来源"), "{finding:?}");
        assert_eq!(finding.citations[0].retrieved_at, "2026-11-29");
    }
    // Only the source on the company's own site makes it verifiable.
    let site = &after.assessment.findings[3];
    assert_eq!(site.citations[0].url, "https://alpha.com/");
    assert!(site.explanation.contains("共 1 条"), "{site:?}");

    // The brief sends the sources the user entered, labels and excerpts included.
    let context = prepare_brief(path.clone(), id, &after.evaluated_at).unwrap();
    assert_eq!((context.total_sources, context.sources.len()), (2, 2));
    assert_eq!(context.sources[0].title, "Fair list");

    let source = change.candidate.manual_sources[0].clone();
    assert_eq!(source.title, "Fair list");
    let change = delete_source(path.clone(), id, source.clone()).unwrap();
    assert_eq!(change.candidate.manual_sources.len(), 1);
    assert!(change.review.evaluation.unwrap().stale);
    assert!(delete_source(path.clone(), id, source).is_err());
    // With the original evidence back, the result is the original one too.
    let again = evaluate(path, id, conditions).unwrap().evaluation.unwrap();
    assert_eq!(again.assessment, before.assessment);
}

#[test]
fn manual_sources_are_validated_limited_and_kept_by_new_searches() {
    let dir = setup();
    let path = dir.path().to_path_buf();
    let id = saved_lead(&path, vec![("Alpha", "https://alpha.com/", "x")]);
    let bad = |change: &dyn Fn(&mut ManualSourceInput)| {
        let mut input = manual("a", "b");
        change(&mut input);
        add_source(path.clone(), id, input).unwrap_err()
    };
    bad(&|i| i.title = " ".into());
    bad(&|i| i.excerpt = " ".into());
    bad(&|i| i.excerpt = "x".repeat(1001));
    bad(&|i| i.url = "file:///etc/passwd".into());
    bad(&|i| i.url = "alpha.com".into());
    bad(&|i| i.observed_on = "2026-13-01".into());
    bad(&|i| i.observed_on = "2999-01-01".into());

    // No link is fine.
    let mut card = manual("Business card", "Met at the fair\nImporter");
    card.url.clear();
    add_source(path.clone(), id, card).unwrap();
    // Saving the lead again from a new search keeps every source.
    let view = record_search(
        path.clone(),
        profile("DE", BuyerType::Importer),
        "again".into(),
        SearchReport {
            results: vec![SearchResult {
                title: "Alpha".into(),
                url: "https://alpha.com/about".into(),
                description: "d".into(),
            }],
            omitted_results: 0,
            retrieved_at: "2026-12-01T00:00:00Z".into(),
        },
    )
    .unwrap();
    mark_candidate(
        path.clone(),
        view.id,
        "alpha.com".into(),
        CandidateStatus::Saved,
        None,
    )
    .unwrap();
    let candidate = crate::leads::list_candidates(path.clone())
        .unwrap()
        .remove(0);
    assert_eq!(candidate.manual_sources.len(), 2);

    for i in 0..18 {
        add_source(path.clone(), id, manual(&format!("s{i}"), "x")).unwrap();
    }
    assert!(add_source(path.clone(), id, manual("one more", "x"))
        .unwrap_err()
        .contains("最多补充 20 条"));
    crate::leads::set_candidate_status(path.clone(), id, CandidateStatus::Ignored, None).unwrap();
    assert!(add_source(path.clone(), id, manual("ignored", "x"))
        .unwrap_err()
        .contains("已忽略"));
    let source = candidate.manual_sources[0].clone();
    assert!(delete_source(path, id, source)
        .unwrap_err()
        .contains("已忽略"));
}

#[test]
fn evidence_stored_before_manual_sources_keeps_its_fingerprint() {
    let old = r#"[{"title":"A","url":"https://alpha.de/","description":"d","retrievedAt":"t","query":"q"}]"#;
    let evidence: Vec<Evidence> = serde_json::from_str(old).unwrap();
    assert!(!evidence[0].manual);
    assert_eq!(serde_json::to_string(&evidence).unwrap(), old);
}

#[test]
fn the_name_of_a_manual_source_is_not_evidence() {
    let conditions = profile("DE", BuyerType::Importer);
    let label = at(
        "https://directory.example/germany",
        "Germany Importers Directory: vacuum flask",
        "Alpha BV, Rotterdam",
    );
    let a = assess(&conditions, "alpha.nl", &[label]);
    assert_eq!(status_of(&a, Dimension::Product), FindingStatus::Unknown);
    assert_eq!(status_of(&a, Dimension::BuyerType), FindingStatus::Unknown);
    assert_eq!(status_of(&a, Dimension::Market), FindingStatus::Conflict);
    // The domain is the evidence; no source on the site exists to cite.
    assert!(a.findings[1].citations.is_empty());
    // A page elsewhere does not make the company's own site verifiable.
    assert_eq!(status_of(&a, Dimension::Verifiable), FindingStatus::Unknown);
    let own = at(
        "https://www.alpha.nl/about",
        "About",
        "Alpha BV imports flasks",
    );
    let b = assess(&conditions, "alpha.nl", &[own]);
    assert_eq!(status_of(&b, Dimension::Verifiable), FindingStatus::Matched);
    assert_eq!(b.findings[1].citations[0].excerpt, "网站域名：alpha.nl");
}

#[test]
fn manual_source_names_do_not_suggest_duplicate_customers() {
    let dir = setup();
    let path = dir.path().to_path_buf();
    let id = saved_lead(&path, vec![("Alpha", "https://alpha.com/", "x")]);
    {
        let conn = storage::open(path.clone()).unwrap();
        conn.execute(
            "INSERT INTO customers(name,company,email,phone,country,source,notes)
             VALUES('Jan','Beta Trading House','','','','','')",
            [],
        )
        .unwrap();
    }
    let change = add_source(path.clone(), id, manual("Beta Trading House list", "x")).unwrap();
    assert!(change.candidate.customer_matches.is_empty());
    assert!(preview_conversion(path, id).unwrap().duplicates.is_empty());
}
