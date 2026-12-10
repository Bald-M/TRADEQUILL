mod agents;
mod ai;
mod amazon_ops_commands;
mod backup_commands;
mod catalog;
mod leads;
mod pages;
mod quote_pdf;
mod search;
mod sources;
mod storage;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use storage::commerce;
use tauri::Manager;

fn app_data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map_err(|error| error.to_string())
}

/// Runs a business-data operation off the main thread while holding the shared data gate.
fn storage_task<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> tauri::async_runtime::JoinHandle<Result<T, String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let _access = storage::shared_access()?;
        operation()
    })
}

#[tauri::command]
async fn workspace_status(app: tauri::AppHandle) -> Result<storage::WorkspaceStatus, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::initialize(data_dir))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn business_snapshot(app: tauri::AppHandle) -> Result<storage::BusinessSnapshot, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::business_snapshot(data_dir))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn save_customer(app: tauri::AppHandle, input: storage::CustomerInput) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::save_customer(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn save_inquiry(app: tauri::AppHandle, input: storage::InquiryInput) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::save_inquiry(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn save_quote(app: tauri::AppHandle, input: storage::QuoteInput) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::save_quote(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn save_sample(app: tauri::AppHandle, input: storage::SampleInput) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::save_sample(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn append_sample_progress(
    app: tauri::AppHandle,
    input: storage::SampleProgressInput,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::append_sample_progress(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn update_sample_shipment(
    app: tauri::AppHandle,
    input: storage::SampleShipmentInput,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::update_sample_shipment(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn save_follow_up_task(
    app: tauri::AppHandle,
    input: storage::FollowUpTaskInput,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::save_follow_up_task(data_dir, input))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn set_follow_up_task_completed(
    app: tauri::AppHandle,
    task_id: i64,
    completed: bool,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::set_follow_up_task_completed(data_dir, task_id, completed))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn due_reminder(
    app: tauri::AppHandle,
    local_date: String,
    local_date_time: String,
) -> Result<Option<storage::ReminderSummary>, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::due_reminder(data_dir, local_date, local_date_time))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn mark_reminder_sent(app: tauri::AppHandle, local_date: String) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || storage::mark_reminder_sent(data_dir, local_date))
        .await
        .map_err(|error| format!("本地存储任务失败：{error}"))?
}

#[tauri::command]
async fn commerce_snapshot(app: tauri::AppHandle) -> Result<commerce::CommerceSnapshot, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::commerce_snapshot(data_dir))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_commerce_product(
    app: tauri::AppHandle,
    input: commerce::ProductInput,
) -> Result<i64, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_product(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_supplier(
    app: tauri::AppHandle,
    input: commerce::SupplierInput,
) -> Result<i64, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_supplier(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_offer(app: tauri::AppHandle, input: commerce::OfferInput) -> Result<i64, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_offer(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_seller(app: tauri::AppHandle, seller: String) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_seller(data_dir, seller))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_structured_quote(
    app: tauri::AppHandle,
    input: commerce::StructuredQuoteInput,
) -> Result<i64, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_structured_quote(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn get_quote_document(
    app: tauri::AppHandle,
    quote_id: i64,
) -> Result<commerce::QuoteDocument, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::get_quote_document(data_dir, quote_id))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn create_order(
    app: tauri::AppHandle,
    quote_id: i64,
    ordered_on: String,
) -> Result<i64, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::create_order(data_dir, quote_id, ordered_on))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn update_order(app: tauri::AppHandle, input: commerce::OrderUpdate) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::update_order(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn transition_order(
    app: tauri::AppHandle,
    input: commerce::OrderTransition,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::transition_order(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn save_order_costs(
    app: tauri::AppHandle,
    input: commerce::CostsInput,
) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::save_order_costs(data_dir, input))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn order_history(
    app: tauri::AppHandle,
    order_id: i64,
) -> Result<Vec<commerce::OrderEvent>, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::order_history(data_dir, order_id))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn draft_cost_from_offer(
    app: tauri::AppHandle,
    order_id: i64,
    line_index: usize,
    offer_id: i64,
    occurred_on: String,
) -> Result<commerce::CostEntry, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || {
        commerce::draft_cost_from_offer(data_dir, order_id, line_index, offer_id, occurred_on)
    })
    .await
    .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn order_report(
    app: tauri::AppHandle,
    filter: commerce::ReportFilter,
) -> Result<commerce::OrderReport, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || commerce::order_report(data_dir, filter))
        .await
        .map_err(|error| format!("本地业务任务失败：{error}"))?
}

#[tauri::command]
async fn import_database(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let data_dir = app_data_dir(&app)?;
    // A reply in flight belongs to the database being replaced.
    app.state::<ChatRuntime>().0.cancel();
    tauri::async_runtime::spawn_blocking(move || {
        // Parent both dialogs to the main window so it stays blocked while they are open.
        let window = app.get_webview_window("main");
        let mut picker = app
            .dialog()
            .file()
            .set_title("加载数据库文件")
            .add_filter("TradeQuill 数据库", &["sqlite3", "db"]);
        if let Some(window) = &window {
            picker = picker.set_parent(window);
        }
        let Some(selected) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        let mut confirm = app
            .dialog()
            .message("加载后，本机当前全部客户、交易与资料会被所选文件的数据替换。替换前自动生成安全备份，保存在应用数据目录的 safety-backups/。所选文件只读取，不会被修改或同步。")
            .title("确认加载数据库")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "加载".into(),
                "取消".into(),
            ));
        if let Some(window) = &window {
            confirm = confirm.parent(window);
        }
        if !confirm.blocking_show() {
            return Ok(None);
        }
        storage::import_database(data_dir, &path).map(Some)
    })
    .await
    .map_err(|error| format!("加载数据库任务失败：{error}"))?
}

#[tauri::command]
async fn export_quote_pdf(app: tauri::AppHandle, quote_id: i64) -> Result<Option<String>, String> {
    let data_dir = app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let quote = {
            let _access = storage::shared_access()?;
            commerce::get_quote_document(data_dir, quote_id)?
        };
        let bytes = quote_pdf::render(&quote)?;
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("保存报价 PDF")
            .add_filter("PDF", &["pdf"])
            .set_file_name(format!("{}.pdf", quote.number))
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        quote_pdf::save(&path, &bytes)?;
        Ok(Some(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        ))
    })
    .await
    .map_err(|error| format!("PDF 导出任务失败：{error}"))?
}

async fn catalog_task<T: Send + 'static>(
    app: tauri::AppHandle,
    operation: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let data_dir = app_data_dir(&app)?;
    storage_task(move || operation(data_dir))
        .await
        .map_err(|_| "本地资料任务未完成，请重试。".to_string())?
}

#[tauri::command]
async fn list_catalog(app: tauri::AppHandle) -> Result<catalog::CatalogSnapshot, String> {
    catalog_task(app, catalog::list_catalog).await
}

#[tauri::command]
async fn save_product(
    app: tauri::AppHandle,
    input: catalog::ProductInput,
) -> Result<catalog::ProductRecord, String> {
    catalog_task(app, move |path| catalog::save_product(path, input)).await
}

#[tauri::command]
async fn set_product_archived(
    app: tauri::AppHandle,
    product_id: i64,
    archived: bool,
) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::set_product_archived(path, product_id, archived)
    })
    .await
}

#[tauri::command]
async fn preview_knowledge_import(
    app: tauri::AppHandle,
    input: catalog::FileImportInput,
) -> Result<catalog::ImportPreview, String> {
    catalog_task(app, move |path| {
        catalog::preview_knowledge_import(path, input)
    })
    .await
}

#[tauri::command]
async fn release_knowledge_preview(app: tauri::AppHandle, token: String) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::release_knowledge_preview(path, token)
    })
    .await
}

#[tauri::command]
async fn save_knowledge(
    app: tauri::AppHandle,
    input: catalog::KnowledgeInput,
) -> Result<catalog::KnowledgeSummary, String> {
    catalog_task(app, move |path| catalog::save_knowledge(path, input)).await
}

#[tauri::command]
async fn get_knowledge_document(
    app: tauri::AppHandle,
    document_id: i64,
) -> Result<catalog::KnowledgeDetail, String> {
    catalog_task(app, move |path| {
        catalog::get_knowledge_document(path, document_id)
    })
    .await
}

#[tauri::command]
async fn set_knowledge_archived(
    app: tauri::AppHandle,
    document_id: i64,
    archived: bool,
) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::set_knowledge_archived(path, document_id, archived)
    })
    .await
}

#[tauri::command]
async fn delete_knowledge(app: tauri::AppHandle, document_id: i64) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::delete_knowledge(path, document_id)
    })
    .await
}

#[tauri::command]
async fn search_knowledge(
    app: tauri::AppHandle,
    input: catalog::KnowledgeSearchInput,
) -> Result<Vec<catalog::KnowledgeSnippet>, String> {
    catalog_task(app, move |path| catalog::search_knowledge(path, input)).await
}

#[tauri::command]
async fn check_knowledge_reference(
    app: tauri::AppHandle,
    document_id: i64,
    version: i64,
) -> Result<String, String> {
    catalog_task(app, move |path| {
        catalog::check_knowledge_reference(path, document_id, version)
    })
    .await
}

#[tauri::command]
async fn find_answer_sources(
    app: tauri::AppHandle,
    input: catalog::answers::FindInput,
) -> Result<catalog::answers::Findings, String> {
    catalog_task(app, move |path| catalog::answers::find_sources(path, input)).await
}

#[tauri::command]
async fn generate_knowledge_answer(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    input: catalog::answers::GenerationInput,
) -> Result<ai::generation::Preview, String> {
    let checked = input.clone();
    let handle = app.clone();
    let preview = ai::generation::run(&runtime, async move {
        let expected = input.expected_settings.clone();
        let plan = settings_blocking(&handle, move |dir| {
            ai::generation::plan(&dir, &ai::KeyringStore, &expected)
        })
        .await?;
        let context = catalog_task(handle, move |path| {
            catalog::answers::prepare_generation(path, input)
        })
        .await?;
        Ok((plan, context))
    })
    .await?;
    // Do not accept an answer if its sources changed while the model was working.
    catalog_task(app, move |path| {
        catalog::answers::prepare_generation(path, checked)
    })
    .await?;
    Ok(preview)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompetitorSummaryInput {
    id: i64,
    expected_revision: i64,
    expected_settings: ai::AiSettings,
}

#[tauri::command]
async fn generate_competitor_summary(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    input: CompetitorSummaryInput,
) -> Result<ai::generation::competitor::SummaryPreview, String> {
    let (id, revision) = (input.id, input.expected_revision);
    let handle = app.clone();
    let preview = ai::generation::competitor::run(&runtime, async move {
        let expected = input.expected_settings;
        let plan = settings_blocking(&handle, move |dir| {
            ai::generation::plan(&dir, &ai::KeyringStore, &expected)
        })
        .await?;
        let context = catalog_task(handle, move |path| {
            catalog::competitors::prepare_summary(path, id, revision)
        })
        .await?;
        Ok((plan, context))
    })
    .await?;
    // Do not offer a summary of a report that changed while the model was working.
    catalog_task(app, move |path| {
        catalog::competitors::prepare_summary(path, id, revision)
    })
    .await?;
    Ok(preview)
}

#[tauri::command]
async fn list_knowledge_answers(
    app: tauri::AppHandle,
) -> Result<Vec<catalog::answers::Answer>, String> {
    catalog_task(app, catalog::answers::list_answers).await
}

#[tauri::command]
async fn save_knowledge_answer(
    app: tauri::AppHandle,
    input: catalog::answers::SaveInput,
) -> Result<catalog::answers::Answer, String> {
    catalog_task(app, move |path| catalog::answers::save_answer(path, input)).await
}

#[tauri::command]
async fn locate_answer_source(
    app: tauri::AppHandle,
    answer_id: i64,
    citation_index: usize,
) -> Result<catalog::answers::LocatedSource, String> {
    catalog_task(app, move |path| {
        catalog::answers::locate_source(path, answer_id, citation_index)
    })
    .await
}

#[tauri::command]
async fn delete_knowledge_answer(app: tauri::AppHandle, answer_id: i64) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::answers::delete_answer(path, answer_id)
    })
    .await
}

#[tauri::command]
async fn list_competitor_reports(
    app: tauri::AppHandle,
) -> Result<Vec<catalog::competitors::ReportView>, String> {
    catalog_task(app, catalog::competitors::list_reports).await
}

#[tauri::command]
async fn save_competitor_report(
    app: tauri::AppHandle,
    input: catalog::competitors::SaveInput,
) -> Result<catalog::competitors::ReportView, String> {
    catalog_task(app, move |path| {
        catalog::competitors::save_report(path, input)
    })
    .await
}

#[tauri::command]
async fn delete_competitor_report(app: tauri::AppHandle, report_id: i64) -> Result<(), String> {
    catalog_task(app, move |path| {
        catalog::competitors::delete_report(path, report_id)
    })
    .await
}

#[tauri::command]
async fn competitor_product_facts(
    app: tauri::AppHandle,
    product_id: i64,
) -> Result<Vec<catalog::competitors::ProductFact>, String> {
    catalog_task(app, move |path| {
        catalog::competitors::product_facts(path, product_id)
    })
    .await
}

async fn settings_blocking<T: Send + 'static>(
    app: &tauri::AppHandle,
    operation: impl FnOnce(std::path::PathBuf) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let data_dir = app_data_dir(app)?;
    tauri::async_runtime::spawn_blocking(move || operation(data_dir))
        .await
        .map_err(|_| "服务设置任务未完成，请重试。".to_string())?
}

#[tauri::command]
async fn ai_status(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
) -> Result<ai::AiStatus, String> {
    let running = runtime.is_running();
    settings_blocking(&app, move |dir| {
        Ok(ai::status(&dir, &ai::KeyringStore, running))
    })
    .await
}

#[tauri::command]
async fn save_ai_settings(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    chat: tauri::State<'_, ChatRuntime>,
    input: ai::AiSettings,
) -> Result<ai::AiSettings, String> {
    let saved = settings_blocking(&app, move |dir| ai::save_settings(&dir, input)).await?;
    runtime.cancel();
    chat.0.cancel();
    Ok(saved)
}

#[tauri::command]
async fn set_ai_credential(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    chat: tauri::State<'_, ChatRuntime>,
    provider: ai::Provider,
    key: String,
) -> Result<(), String> {
    settings_blocking(&app, move |_| {
        ai::set_credential(&ai::KeyringStore, provider, &key)
    })
    .await?;
    runtime.cancel();
    chat.0.cancel();
    Ok(())
}

#[tauri::command]
async fn clear_ai_credential(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    chat: tauri::State<'_, ChatRuntime>,
    provider: ai::Provider,
) -> Result<(), String> {
    settings_blocking(&app, move |_| {
        ai::clear_credential(&ai::KeyringStore, provider)
    })
    .await?;
    runtime.cancel();
    chat.0.cancel();
    Ok(())
}

#[tauri::command]
async fn test_ai_connection(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
) -> Result<ai::ConnectionReport, String> {
    let plan = settings_blocking(&app, |dir| ai::plan_test(&dir, &ai::KeyringStore));
    ai::run_test(&runtime, plan).await
}

#[tauri::command]
fn cancel_ai_test(runtime: tauri::State<'_, ai::AiRuntime>) -> bool {
    runtime.cancel()
}

#[tauri::command]
async fn list_ai_models(
    app: tauri::AppHandle,
    provider: ai::Provider,
) -> Result<Vec<ai::ModelOption>, String> {
    let key = settings_blocking(&app, move |_| {
        ai::model_list_key(&ai::KeyringStore, provider)
    })
    .await?;
    ai::fetch_models(provider, provider.endpoint(), &key).await
}

/// Chat replies use their own request slot, so a long conversation does not block
/// tests or other generation; changing AI settings or keys stops both.
#[derive(Default)]
pub(crate) struct ChatRuntime(pub(crate) ai::AiRuntime);

async fn chat_task<T: Send + 'static>(
    app: &tauri::AppHandle,
    operation: impl FnOnce(&mut rusqlite::Connection) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let data_dir = app_data_dir(app)?;
    storage_task(move || operation(&mut storage::open(data_dir)?))
        .await
        .map_err(|_| "本地对话记录任务未完成，请重试。".to_string())?
}

#[tauri::command]
async fn list_chat_sessions(app: tauri::AppHandle) -> Result<Vec<ai::chat::Session>, String> {
    chat_task(&app, |db| ai::chat::list_sessions(db)).await
}

#[tauri::command]
async fn create_chat_session(
    app: tauri::AppHandle,
    choice: ai::chat::ModelChoice,
) -> Result<ai::chat::Session, String> {
    chat_task(&app, move |db| ai::chat::create_session(db, choice)).await
}

#[tauri::command]
async fn rename_chat_session(
    app: tauri::AppHandle,
    id: i64,
    title: String,
) -> Result<ai::chat::Session, String> {
    chat_task(&app, move |db| ai::chat::rename_session(db, id, &title)).await
}

#[tauri::command]
async fn delete_chat_session(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    chat_task(&app, move |db| ai::chat::delete_session(db, id)).await
}

#[tauri::command]
async fn set_chat_session_model(
    app: tauri::AppHandle,
    id: i64,
    choice: ai::chat::ModelChoice,
) -> Result<ai::chat::Session, String> {
    chat_task(&app, move |db| ai::chat::set_session_model(db, id, choice)).await
}

#[tauri::command]
async fn list_chat_messages(
    app: tauri::AppHandle,
    session_id: i64,
) -> Result<Vec<ai::chat::Message>, String> {
    chat_task(&app, move |db| ai::chat::messages(db, session_id)).await
}

/// Sends `content` (or, without it, regenerates the last reply) with `choice`, streaming
/// visible text to `on_text`. An error means nothing was stored or sent; once the user
/// message is stored, failures come back in the result with any partial reply saved.
async fn chat_reply(
    app: tauri::AppHandle,
    runtime: &ChatRuntime,
    session_id: i64,
    content: Option<String>,
    choice: ai::chat::ModelChoice,
    on_text: tauri::ipc::Channel<String>,
) -> Result<ai::chat::SendResult, String> {
    let handle = app.clone();
    let (outcome, target) = ai::chat::run(
        &runtime.0,
        async move {
            let planned = choice.clone();
            let plan = settings_blocking(&handle, move |dir| {
                ai::chat::plan(&dir, &ai::KeyringStore, planned)
            })
            .await?;
            let (turns, target) = chat_task(&handle, move |db| {
                let regenerate = match content {
                    Some(content) => {
                        ai::chat::add_user_message(db, session_id, &content, &choice)?;
                        false
                    }
                    None => {
                        ai::chat::set_session_model(db, session_id, choice)?;
                        true
                    }
                };
                ai::chat::history(db, session_id, regenerate)
            })
            .await?;
            Ok((plan, turns, target))
        },
        |text| {
            let _ = on_text.send(text.to_string());
        },
    )
    .await?;
    chat_task(&app, move |db| ai::chat::save_outcome(db, target, outcome)).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatSendInput {
    session_id: i64,
    content: String,
    choice: ai::chat::ModelChoice,
}

#[tauri::command]
async fn send_chat_message(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ChatRuntime>,
    input: ChatSendInput,
    on_text: tauri::ipc::Channel<String>,
) -> Result<ai::chat::SendResult, String> {
    chat_reply(
        app,
        &runtime,
        input.session_id,
        Some(input.content),
        input.choice,
        on_text,
    )
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRegenerateInput {
    session_id: i64,
    choice: ai::chat::ModelChoice,
}

#[tauri::command]
async fn regenerate_chat_reply(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ChatRuntime>,
    input: ChatRegenerateInput,
    on_text: tauri::ipc::Channel<String>,
) -> Result<ai::chat::SendResult, String> {
    chat_reply(app, &runtime, input.session_id, None, input.choice, on_text).await
}

#[tauri::command]
fn stop_chat_reply(runtime: tauri::State<'_, ChatRuntime>) -> bool {
    runtime.0.cancel()
}

#[tauri::command]
fn chat_reply_running(runtime: tauri::State<'_, ChatRuntime>) -> bool {
    runtime.0.is_running()
}

#[tauri::command]
async fn search_status(app: tauri::AppHandle) -> Result<search::SearchStatus, String> {
    let handle = app.clone();
    settings_blocking(&app, move |dir| {
        let running = handle.state::<search::SearchRuntime>().is_running();
        Ok(search::status(&dir, &ai::KeyringStore, running))
    })
    .await
}

#[tauri::command]
async fn save_search_settings(
    app: tauri::AppHandle,
    input: search::SearchSettings,
) -> Result<search::SearchSettings, String> {
    let handle = app.clone();
    settings_blocking(&app, move |dir| {
        let saved = handle
            .state::<search::SearchRuntime>()
            .update(|| search::save_settings(&dir, input))?;
        // A page being read was allowed by the old setting.
        if !saved.read_pages {
            handle.state::<pages::PageRuntime>().cancel(None)?;
        }
        Ok(saved)
    })
    .await
}

#[tauri::command]
async fn set_search_credential(app: tauri::AppHandle, key: String) -> Result<(), String> {
    let handle = app.clone();
    settings_blocking(&app, move |_| {
        handle
            .state::<search::SearchRuntime>()
            .update(|| search::set_credential(&ai::KeyringStore, &key))
    })
    .await
}

#[tauri::command]
async fn clear_search_credential(app: tauri::AppHandle) -> Result<(), String> {
    let handle = app.clone();
    settings_blocking(&app, move |_| {
        handle
            .state::<search::SearchRuntime>()
            .update(|| search::clear_credential(&ai::KeyringStore))
    })
    .await
}

#[tauri::command]
async fn test_search_connection(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, search::SearchRuntime>,
) -> Result<search::SearchReport, String> {
    let handle = app.clone();
    let prepared = settings_blocking(&app, move |dir| {
        handle
            .state::<search::SearchRuntime>()
            .prepare(&dir, &ai::KeyringStore)
    })
    .await?;
    search::run_test(&runtime, prepared).await
}

#[tauri::command]
async fn cancel_search_test(app: tauri::AppHandle) -> Result<bool, String> {
    let handle = app.clone();
    settings_blocking(&app, move |_| {
        handle.state::<search::SearchRuntime>().cancel()
    })
    .await
}

#[tauri::command]
fn lead_countries() -> Vec<(&'static str, &'static str)> {
    leads::COUNTRIES.to_vec()
}

#[tauri::command]
fn preview_lead_query(criteria: leads::Criteria) -> Result<String, String> {
    leads::build_query(criteria)
}

/// Runs one reviewed lead search through the shared, cancellable search runtime.
#[tauri::command]
async fn search_leads(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, search::SearchRuntime>,
    input: leads::SearchInput,
) -> Result<leads::SearchView, String> {
    let (criteria, query) = leads::web_query(&input)?;
    let handle = app.clone();
    let prepared = settings_blocking(&app, move |dir| {
        handle
            .state::<search::SearchRuntime>()
            .prepare(&dir, &ai::KeyringStore)
    })
    .await?;
    let text = query.q.clone();
    let report = search::run_query(&runtime, prepared, query).await?;
    catalog_task(app, move |dir| {
        leads::record_search(dir, criteria, text, report)
    })
    .await
}

#[tauri::command]
async fn list_lead_searches(app: tauri::AppHandle) -> Result<Vec<leads::SearchSummary>, String> {
    catalog_task(app, leads::list_searches).await
}

#[tauri::command]
async fn get_lead_search(
    app: tauri::AppHandle,
    search_id: i64,
) -> Result<leads::SearchView, String> {
    catalog_task(app, move |dir| leads::get_search(dir, search_id)).await
}

#[tauri::command]
async fn mark_lead_candidate(
    app: tauri::AppHandle,
    search_id: i64,
    domain: String,
    status: leads::CandidateStatus,
    name: Option<String>,
) -> Result<leads::Candidate, String> {
    catalog_task(app, move |dir| {
        leads::mark_candidate(dir, search_id, domain, status, name)
    })
    .await
}

#[tauri::command]
async fn set_lead_candidate_status(
    app: tauri::AppHandle,
    candidate_id: i64,
    status: leads::CandidateStatus,
    name: Option<String>,
) -> Result<leads::Candidate, String> {
    catalog_task(app, move |dir| {
        leads::set_candidate_status(dir, candidate_id, status, name)
    })
    .await
}

#[tauri::command]
async fn list_lead_candidates(app: tauri::AppHandle) -> Result<Vec<leads::Candidate>, String> {
    catalog_task(app, leads::list_candidates).await
}

#[tauri::command]
fn lead_rules() -> leads::evaluation::RuleSet {
    leads::evaluation::rules()
}

#[tauri::command]
async fn lead_default_profile(
    app: tauri::AppHandle,
    candidate_id: i64,
) -> Result<Option<leads::Criteria>, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::default_profile(dir, candidate_id)
    })
    .await
}

#[tauri::command]
async fn evaluate_lead(
    app: tauri::AppHandle,
    candidate_id: i64,
    profile: leads::Criteria,
) -> Result<leads::evaluation::LeadReview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::evaluate(dir, candidate_id, profile)
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LeadBriefInput {
    candidate_id: i64,
    expected_evaluated_at: String,
    expected_settings: ai::AiSettings,
}

#[tauri::command]
fn preview_competitor_query(
    subject: catalog::competitors::search::SubjectInput,
) -> Result<String, String> {
    catalog::competitors::search::build_query(&subject)
}

#[tauri::command]
async fn search_competitor(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, search::SearchRuntime>,
    input: catalog::competitors::search::CompetitorSearchInput,
) -> Result<catalog::competitors::search::Snapshot, String> {
    let (subject, query) = catalog::competitors::search::web_query(&input)?;
    let handle = app.clone();
    let prepared = settings_blocking(&app, move |dir| {
        handle
            .state::<search::SearchRuntime>()
            .prepare(&dir, &ai::KeyringStore)
    })
    .await?;
    let text = query.q.clone();
    let report = search::run_query(&runtime, prepared, query).await?;
    catalog_task(app, move |dir| {
        catalog::competitors::search::record(dir, subject, text, report)
    })
    .await
}

#[tauri::command]
async fn list_competitor_searches(
    app: tauri::AppHandle,
) -> Result<Vec<catalog::competitors::search::Snapshot>, String> {
    catalog_task(app, catalog::competitors::search::list).await
}

#[tauri::command]
async fn read_competitor_page(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, pages::PageRuntime>,
    input: catalog::competitors::pages::PageInput,
) -> Result<catalog::competitors::pages::PageSnapshot, String> {
    let subject = input.subject.checked()?;
    let handle = app.clone();
    let request_id = input.request_id.clone();
    let prepared = settings_blocking(&app, move |dir| {
        handle
            .state::<pages::PageRuntime>()
            .prepare(&dir, &request_id)
    })
    .await?;
    let read = pages::read(&runtime, prepared, &input.url).await?;
    let read_id = read.id();
    let handle = app.clone();
    let result = catalog_task(app, move |dir| {
        catalog::competitors::pages::record_read(
            dir,
            subject,
            read,
            &handle.state::<pages::PageRuntime>(),
        )
    })
    .await;
    // Also release the request if the data gate refused the task before its closure ran.
    runtime.finish(read_id);
    result
}

#[tauri::command]
async fn cancel_page_read(app: tauri::AppHandle, request_id: String) -> Result<bool, String> {
    let handle = app.clone();
    settings_blocking(&app, move |_| {
        handle
            .state::<pages::PageRuntime>()
            .cancel(Some(&request_id))
    })
    .await
}

#[tauri::command]
async fn list_competitor_pages(
    app: tauri::AppHandle,
    subject: catalog::competitors::search::SubjectInput,
) -> Result<Vec<catalog::competitors::pages::PageSnapshot>, String> {
    catalog_task(app, move |dir| {
        catalog::competitors::pages::list(dir, subject)
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LeadQueryInput {
    request: String,
    expected_settings: ai::AiSettings,
}

#[tauri::command]
async fn parse_lead_request(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    input: LeadQueryInput,
) -> Result<ai::generation::lead_query::QueryPreview, String> {
    ai::generation::lead_query::run(&runtime, async move {
        let context = ai::generation::lead_query::prepare(&input.request)?;
        let expected = input.expected_settings;
        let plan = settings_blocking(&app, move |dir| {
            ai::generation::plan(&dir, &ai::KeyringStore, &expected)
        })
        .await?;
        Ok((plan, context))
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConversationRequest {
    #[serde(flatten)]
    conversation: ai::generation::conversation::ConversationInput,
    expected_settings: ai::AiSettings,
}

/// Sends the reviewed conversation once; nothing is saved.
#[tauri::command]
async fn analyze_conversation(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    input: ConversationRequest,
) -> Result<ai::generation::Preview, String> {
    ai::generation::conversation::run(&runtime, async move {
        let conversation = input.conversation;
        let context = catalog_task(app.clone(), move |dir| {
            ai::generation::conversation::prepare(dir, &conversation)
        })
        .await?;
        let expected = input.expected_settings;
        let plan = settings_blocking(&app, move |dir| {
            ai::generation::plan(&dir, &ai::KeyringStore, &expected)
        })
        .await?;
        Ok((plan, context))
    })
    .await
}

#[tauri::command]
async fn generate_lead_brief(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, ai::AiRuntime>,
    input: LeadBriefInput,
) -> Result<ai::generation::lead::BriefPreview, String> {
    let (id, evaluated_at) = (input.candidate_id, input.expected_evaluated_at);
    let checked = evaluated_at.clone();
    let handle = app.clone();
    let preview = ai::generation::lead::run(&runtime, async move {
        let expected = input.expected_settings;
        let plan = settings_blocking(&handle, move |dir| {
            ai::generation::plan(&dir, &ai::KeyringStore, &expected)
        })
        .await?;
        let context = catalog_task(handle, move |dir| {
            leads::evaluation::prepare_brief(dir, id, &evaluated_at)
        })
        .await?;
        Ok((plan, context))
    })
    .await?;
    // Do not offer a brief for evidence or an evaluation that changed meanwhile.
    catalog_task(app, move |dir| {
        leads::evaluation::prepare_brief(dir, id, &checked)
    })
    .await?;
    Ok(preview)
}

#[tauri::command]
async fn save_lead_brief(
    app: tauri::AppHandle,
    candidate_id: i64,
    input: leads::evaluation::BriefInput,
) -> Result<leads::evaluation::LeadReview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::save_brief(dir, candidate_id, input)
    })
    .await
}

#[tauri::command]
async fn clear_lead_brief(
    app: tauri::AppHandle,
    candidate_id: i64,
) -> Result<leads::evaluation::LeadReview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::clear_brief(dir, candidate_id)
    })
    .await
}

#[tauri::command]
async fn list_lead_reviews(
    app: tauri::AppHandle,
) -> Result<Vec<leads::evaluation::LeadReview>, String> {
    catalog_task(app, leads::evaluation::list_reviews).await
}

#[tauri::command]
async fn add_lead_source(
    app: tauri::AppHandle,
    candidate_id: i64,
    input: leads::evaluation::ManualSourceInput,
) -> Result<leads::evaluation::SourceChange, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::add_source(dir, candidate_id, input)
    })
    .await
}

#[tauri::command]
async fn delete_lead_source(
    app: tauri::AppHandle,
    candidate_id: i64,
    source: leads::Evidence,
) -> Result<leads::evaluation::SourceChange, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::delete_source(dir, candidate_id, source)
    })
    .await
}

#[tauri::command]
async fn save_lead_review(
    app: tauri::AppHandle,
    candidate_id: i64,
    input: leads::evaluation::ReviewInput,
) -> Result<leads::evaluation::LeadReview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::save_review(dir, candidate_id, input)
    })
    .await
}

#[tauri::command]
async fn preview_lead_conversion(
    app: tauri::AppHandle,
    candidate_id: i64,
) -> Result<leads::evaluation::ConversionPreview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::preview_conversion(dir, candidate_id)
    })
    .await
}

#[tauri::command]
async fn convert_lead(
    app: tauri::AppHandle,
    candidate_id: i64,
    input: leads::evaluation::ConvertInput,
) -> Result<leads::evaluation::LeadReview, String> {
    catalog_task(app, move |dir| {
        leads::evaluation::convert(dir, candidate_id, input)
    })
    .await
}

fn agent_keys() -> ai::NamedKeyring {
    ai::NamedKeyring {
        service: agents::registry::TOKEN_SERVICE,
    }
}

fn source_keys() -> ai::NamedKeyring {
    ai::NamedKeyring {
        service: sources::SERVICE,
    }
}

#[tauri::command]
async fn agent_overview(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, agents::server::AgentRuntime>,
) -> Result<agents::AgentOverview, String> {
    let service = runtime.state();
    settings_blocking(&app, move |dir| {
        let port = agents::server::load_settings(&dir)
            .map(|s| s.port)
            .unwrap_or(agents::server::DEFAULT_PORT);
        let conn = agents::store::open(&dir)?;
        Ok(agents::AgentOverview {
            service,
            port,
            platform: agents::Platform::current(),
            agents: agents::store::list_agents(&conn)?,
            audit: agents::store::recent_audit(&conn, 20)?,
        })
    })
    .await
}

#[tauri::command]
async fn start_agent_service(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, agents::server::AgentRuntime>,
) -> Result<agents::server::ServiceState, String> {
    Ok(runtime.start(app_data_dir(&app)?).await)
}

#[tauri::command]
async fn stop_agent_service(
    runtime: tauri::State<'_, agents::server::AgentRuntime>,
) -> Result<agents::server::ServiceState, String> {
    Ok(runtime.stop().await)
}

#[tauri::command]
async fn set_agent_port(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, agents::server::AgentRuntime>,
    port: u16,
) -> Result<agents::server::ServiceState, String> {
    let dir = app_data_dir(&app)?;
    let save_dir = dir.clone();
    settings_blocking(&app, move |_| {
        agents::server::save_settings(&save_dir, agents::server::AgentSettings { port })
    })
    .await?;
    if matches!(
        runtime.state(),
        agents::server::ServiceState::Running { .. }
    ) {
        return Ok(runtime.start(dir).await);
    }
    Ok(runtime.state())
}

#[tauri::command]
async fn create_agent(
    app: tauri::AppHandle,
    input: agents::registry::NewAgentInput,
) -> Result<agents::registry::CreatedAgent, String> {
    let handle = app.clone();
    settings_blocking(&app, move |dir| {
        let conn = agents::store::open(&dir)?;
        let runtime = handle.state::<agents::server::AgentRuntime>();
        agents::registry::create(&conn, &agent_keys(), runtime.index(), input)
    })
    .await
}

#[tauri::command]
async fn set_agent_status(
    app: tauri::AppHandle,
    id: String,
    status: agents::AgentStatus,
) -> Result<agents::AgentRecord, String> {
    let handle = app.clone();
    settings_blocking(&app, move |dir| {
        let conn = agents::store::open(&dir)?;
        let runtime = handle.state::<agents::server::AgentRuntime>();
        agents::registry::set_status(&conn, runtime.index(), &id, status)
    })
    .await
}

#[tauri::command]
async fn reset_agent_token(
    app: tauri::AppHandle,
    id: String,
) -> Result<agents::registry::CreatedAgent, String> {
    let handle = app.clone();
    settings_blocking(&app, move |dir| {
        let conn = agents::store::open(&dir)?;
        let runtime = handle.state::<agents::server::AgentRuntime>();
        agents::registry::reset_token(&conn, &agent_keys(), runtime.index(), &id)
    })
    .await
}

#[tauri::command]
async fn test_agent_connection(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, agents::server::AgentRuntime>,
    id: String,
) -> Result<agents::probe::ProbeReport, String> {
    let agents::server::ServiceState::Running { port } = runtime.state() else {
        return Err("MCP 服务未启动。".into());
    };
    let token = settings_blocking(&app, move |_| {
        agents::registry::get_token(&agent_keys(), &id)
    })
    .await?
    .ok_or("未找到该 Agent 的令牌，请重置令牌后重试。")?;
    agents::probe::run(port, token).await
}

#[tauri::command]
async fn source_status(app: tauri::AppHandle) -> Result<sources::SourceStatus, String> {
    settings_blocking(&app, |_| Ok(sources::status(&source_keys()))).await
}

#[tauri::command]
async fn set_source_credential(app: tauri::AppHandle, key: String) -> Result<(), String> {
    settings_blocking(&app, move |_| sources::set_credential(&source_keys(), &key)).await
}

#[tauri::command]
async fn clear_source_credential(app: tauri::AppHandle) -> Result<(), String> {
    settings_blocking(&app, |_| sources::clear_credential(&source_keys())).await
}

#[tauri::command]
async fn test_source_connection() -> Result<sources::ToolsReport, String> {
    sources::test(&source_keys(), sources::ENDPOINT).await
}

pub fn run() {
    if catalog::maybe_run_pdf_worker() {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(ai::AiRuntime::default())
        .manage(ChatRuntime::default())
        .manage(storage::restore::RestoreRuntime::default())
        .manage(search::SearchRuntime::default())
        .manage(pages::PageRuntime::default())
        .manage(agents::server::AgentRuntime::default())
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(dir) = app_data_dir(&handle) {
                    let runtime = handle.state::<agents::server::AgentRuntime>();
                    runtime.start(dir).await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            workspace_status,
            backup_commands::create_backup,
            backup_commands::verify_backup,
            backup_commands::prepare_restore,
            backup_commands::confirm_restore,
            backup_commands::cancel_restore,
            backup_commands::cleanup_restore_previous,
            import_database,
            export_quote_pdf,
            business_snapshot,
            save_customer,
            save_inquiry,
            save_quote,
            save_sample,
            append_sample_progress,
            update_sample_shipment,
            save_follow_up_task,
            set_follow_up_task_completed,
            due_reminder,
            mark_reminder_sent,
            commerce_snapshot,
            save_commerce_product,
            save_supplier,
            save_offer,
            save_seller,
            save_structured_quote,
            get_quote_document,
            create_order,
            update_order,
            transition_order,
            save_order_costs,
            order_history,
            draft_cost_from_offer,
            order_report,
            list_catalog,
            save_product,
            set_product_archived,
            preview_knowledge_import,
            release_knowledge_preview,
            save_knowledge,
            get_knowledge_document,
            set_knowledge_archived,
            delete_knowledge,
            search_knowledge,
            check_knowledge_reference,
            find_answer_sources,
            generate_knowledge_answer,
            generate_competitor_summary,
            list_knowledge_answers,
            save_knowledge_answer,
            locate_answer_source,
            delete_knowledge_answer,
            list_competitor_reports,
            save_competitor_report,
            delete_competitor_report,
            competitor_product_facts,
            ai_status,
            save_ai_settings,
            set_ai_credential,
            clear_ai_credential,
            test_ai_connection,
            cancel_ai_test,
            list_ai_models,
            list_chat_sessions,
            create_chat_session,
            rename_chat_session,
            delete_chat_session,
            set_chat_session_model,
            list_chat_messages,
            send_chat_message,
            regenerate_chat_reply,
            stop_chat_reply,
            chat_reply_running,
            search_status,
            save_search_settings,
            set_search_credential,
            clear_search_credential,
            test_search_connection,
            cancel_search_test,
            lead_countries,
            preview_lead_query,
            search_leads,
            list_lead_searches,
            get_lead_search,
            mark_lead_candidate,
            set_lead_candidate_status,
            list_lead_candidates,
            lead_rules,
            lead_default_profile,
            evaluate_lead,
            list_lead_reviews,
            preview_competitor_query,
            search_competitor,
            list_competitor_searches,
            read_competitor_page,
            cancel_page_read,
            list_competitor_pages,
            parse_lead_request,
            analyze_conversation,
            generate_lead_brief,
            save_lead_brief,
            clear_lead_brief,
            add_lead_source,
            delete_lead_source,
            save_lead_review,
            preview_lead_conversion,
            convert_lead,
            agent_overview,
            start_agent_service,
            stop_agent_service,
            set_agent_port,
            create_agent,
            set_agent_status,
            reset_agent_token,
            test_agent_connection,
            source_status,
            set_source_credential,
            clear_source_credential,
            test_source_connection,
            amazon_ops_commands::list_ops_tasks,
            amazon_ops_commands::create_ops_task,
            amazon_ops_commands::update_ops_task,
            amazon_ops_commands::list_ops_board,
            amazon_ops_commands::estimate_ops_task_quota,
            amazon_ops_commands::list_ops_task_runs,
            amazon_ops_commands::list_ops_candidates,
            amazon_ops_commands::get_ops_evidence,
            amazon_ops_commands::get_ops_calculation,
            amazon_ops_commands::list_ops_params,
            amazon_ops_commands::save_ops_param,
            amazon_ops_commands::list_ops_suggestions,
            amazon_ops_commands::decide_ops_suggestion,
            amazon_ops_commands::list_ops_audit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running TradeQuill");
}
