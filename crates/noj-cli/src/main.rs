//! Headless command line entry point (E10; zero Tauri linkage).
#![allow(clippy::print_stdout, clippy::print_stderr)]
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Arg, ArgAction, Command};
use noj_core::run::{DriverError, RunEvent, RunSelection, RunStatus};
use noj_core::testcase::ActionKind;
use noj_core::{
    match_tag_expression, resolve_locator_order, validate_suite, BrowserKind, Profile, RunObserver,
    DEFAULT_SECRET_ENV,
};
use noj_driver::cdp::{CdpDriver, Emulation};
use noj_driver::detect::{detect, DetectEnv, DetectedBrowser};
use noj_driver::launch::BrowserProcess;
use noj_driver::port::BrowserDriver;
use noj_engine::resource::SysResourceProbe;
use noj_engine::scheduler::{run_suite, DriverFactory, SuitePorts, SuiteRequest};
use noj_engine::{EnginePorts, RunRequest, TeeObserver};
use noj_store::{
    export_report, new_run_id, new_test_id, ChainSecretStore, Deps, EnvSecretStore,
    FsElementSource, FsTestSource, KeyringSecretStore, LaunchedFrom, OpenWorkspace, ReportFormat,
    RunKind, RunMeta, StdFileSystem, SystemClock,
};
use tokio_util::sync::CancellationToken;

/// R11.3: exit code 3 = browser or infrastructure error. A browser still alive at exit is one.
pub(crate) fn final_code(code: u8, killed: usize) -> u8 {
    if killed > 0 && code == 0 {
        3
    } else {
        code
    }
}

fn build_cli() -> Command {
    Command::new("noj-cli")
        .about("Headless NOJ Test CLI runner")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("run")
                .about("Run a test, suite, or tag selection")
                .arg(
                    Arg::new("workspace")
                        .required(true)
                        .help("Path to workspace folder"),
                )
                .arg(
                    Arg::new("test")
                        .long("test")
                        .value_name("PATH")
                        .help("Test path (without .yml)"),
                )
                .arg(
                    Arg::new("suite")
                        .long("suite")
                        .value_name("NAME")
                        .help("Suite name"),
                )
                .arg(
                    Arg::new("tag")
                        .long("tag")
                        .value_name("EXPR")
                        .help("Tag expression"),
                )
                .arg(
                    Arg::new("env")
                        .long("env")
                        .value_name("NAME")
                        .help("Environment name"),
                )
                .arg(
                    Arg::new("profile")
                        .long("profile")
                        .value_name("NAME")
                        .help("Browser profile name"),
                )
                .arg(
                    Arg::new("data")
                        .long("data")
                        .value_name("PATH")
                        .help("CSV or JSON data file (workspace-relative)"),
                )
                .arg(
                    Arg::new("workers")
                        .long("workers")
                        .value_name("N")
                        .value_parser(clap::value_parser!(u32))
                        .help("Max parallel workers"),
                )
                .arg(
                    Arg::new("var")
                        .long("var")
                        .value_name("KEY=VALUE")
                        .action(ArgAction::Append)
                        .help("CLI variable override"),
                )
                .arg(
                    Arg::new("record-video")
                        .long("record-video")
                        .action(ArgAction::SetTrue)
                        .help("Record video on failure via local ffmpeg"),
                )
                .arg(
                    Arg::new("allow-scripts")
                        .long("allow-scripts")
                        .action(ArgAction::SetTrue)
                        .help("Allow executing sandboxed script steps (SEC-57)"),
                )
                .arg(
                    Arg::new("report-html")
                        .long("report-html")
                        .value_name("PATH")
                        .help("Export HTML report to path"),
                )
                .arg(
                    Arg::new("report-junit")
                        .long("report-junit")
                        .value_name("PATH")
                        .help("Export JUnit XML report to path"),
                )
                .arg(
                    Arg::new("report-json")
                        .long("report-json")
                        .value_name("PATH")
                        .help("Export JSON report to path"),
                )
                .arg(
                    Arg::new("verbose")
                        .long("verbose")
                        .action(ArgAction::SetTrue)
                        .help("Verbose step output"),
                ),
        )
        .subcommand(
            Command::new("validate")
                .about("Validate all tests and suites in a workspace")
                .arg(
                    Arg::new("workspace")
                        .required(true)
                        .help("Path to workspace folder"),
                ),
        )
        .subcommand(
            Command::new("list")
                .about("List tests, environments, and suites in a workspace")
                .arg(
                    Arg::new("workspace")
                        .required(true)
                        .help("Path to workspace folder"),
                ),
        )
}

struct CliObserver {
    verbose: bool,
}

impl RunObserver for CliObserver {
    fn on_event(&self, event: RunEvent) {
        if !self.verbose {
            return;
        }
        match event {
            RunEvent::Started {
                test_path,
                test_name,
                ..
            } => eprintln!("[start] {test_name} ({test_path})"),
            RunEvent::StepFinished { result } => {
                eprintln!(
                    "  [{:?}] #{} {} ({:?}) {}ms",
                    result.status, result.seq, result.step_id, result.action, result.duration_ms
                );
            }
            RunEvent::Finished {
                status,
                duration_ms,
                ..
            } => eprintln!("[done] {status:?} ({duration_ms}ms)"),
            _ => {}
        }
    }
}

struct CliDriverFactory {
    browser: DetectedBrowser,
    profile: Profile,
    env: DetectEnv,
    test_id_attribute: String,
}

#[async_trait::async_trait]
impl DriverFactory for CliDriverFactory {
    async fn create(&self) -> Result<Arc<dyn BrowserDriver>, DriverError> {
        if matches!(
            self.browser.kind,
            BrowserKind::Firefox | BrowserKind::Safari
        ) {
            let wd = noj_driver::webdriver::WebDriverDriver::launch(
                self.browser.kind,
                &self.profile,
                self.test_id_attribute.clone(),
            )
            .await?;
            return Ok(Arc::new(wd));
        }
        let process = BrowserProcess::launch(&self.browser, &self.profile, &self.env)
            .await
            .map_err(|e| DriverError::Protocol(e.to_string()))?;
        let driver = CdpDriver::connect_launched(
            process,
            self.test_id_attribute.clone(),
            Emulation::from_profile(&self.profile),
        )
        .await
        .map_err(|e| DriverError::Protocol(e.to_string()))?;
        Ok(Arc::new(driver))
    }
}

fn open_ws(path: &str) -> Result<OpenWorkspace, u8> {
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(SystemClock),
    };
    let ws = OpenWorkspace::open(Path::new(path), deps).map_err(|e| {
        eprintln!("error: failed to open workspace '{path}': {e}");
        2u8
    })?;
    if let Some(ro) = &ws.info().read_only {
        eprintln!(
            "error: workspace schemaVersion {} is newer than supported {}",
            ro.found_version, ro.supported_version
        );
        return Err(2);
    }
    Ok(ws)
}

fn cmd_list(workspace_path: &str) -> u8 {
    let ws = match open_ws(workspace_path) {
        Ok(w) => w,
        Err(c) => return c,
    };
    let tests = match ws.list_tests() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let envs = ws.list_environments().unwrap_or_default();
    let suites = ws.list_suites().unwrap_or_default();

    println!("Workspace: {}", ws.info().name);
    println!("Tests ({}):", tests.len());
    for t in &tests {
        println!("  {} — {}", t.path, t.name);
    }
    println!("Environments ({}):", envs.len());
    for e in &envs {
        println!("  {}", e.name);
    }
    println!("Suites ({}):", suites.len());
    for s in &suites {
        println!("  {}", s.name);
    }
    0
}

fn cmd_validate(workspace_path: &str) -> u8 {
    let mut ws = match open_ws(workspace_path) {
        Ok(w) => w,
        Err(c) => return c,
    };
    let tests = match ws.list_tests() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let mut errors = 0usize;
    for t in &tests {
        match ws.read_test(&t.path) {
            Ok(view) => {
                if let Some(ro) = view.read_only {
                    eprintln!(
                        "error: test '{}' has unsupported schemaVersion {} (supported {})",
                        t.path, ro.found_version, ro.supported_version
                    );
                    errors += 1;
                    continue;
                }
                match ws.validate_test(&t.path) {
                    Ok(issues) => {
                        for issue in issues {
                            eprintln!(
                                "error: test '{}' ({:?}): {}",
                                t.path, issue.code, issue.message
                            );
                            errors += 1;
                        }
                    }
                    Err(e) => {
                        eprintln!("error: validating '{}': {e}", t.path);
                        errors += 1;
                    }
                }
            }
            Err(e) => {
                eprintln!("error: reading test '{}': {e}", t.path);
                errors += 1;
            }
        }
    }
    match ws.list_suites() {
        Ok(suites) => {
            for s in suites {
                for msg in validate_suite(&s) {
                    eprintln!("error: suite '{}': {msg}", s.name);
                    errors += 1;
                }
            }
        }
        Err(e) => {
            eprintln!("error: listing suites: {e}");
            errors += 1;
        }
    }
    if errors > 0 {
        eprintln!("Validation failed with {errors} error(s).");
        2
    } else {
        println!("Validation passed ({} test(s)).", tests.len());
        0
    }
}

fn export_requested_reports(
    ws: &OpenWorkspace,
    run_id: &str,
    html_path: Option<&String>,
    junit_path: Option<&String>,
    json_path: Option<&String>,
) -> Result<(), u8> {
    if html_path.is_none() && junit_path.is_none() && json_path.is_none() {
        return Ok(());
    }
    let detail = ws.get_run(run_id).map_err(|e| {
        eprintln!("error: failed loading run '{run_id}' for report export: {e}");
        3u8
    })?;
    let fs = StdFileSystem;
    for (opt, fmt) in [
        (html_path, ReportFormat::Html),
        (junit_path, ReportFormat::Junit),
        (json_path, ReportFormat::Json),
    ] {
        if let Some(p) = opt {
            export_report(&detail, fmt, Path::new(p), &fs).map_err(|e| {
                eprintln!("error: failed writing report '{p}': {e}");
                3u8
            })?;
        }
    }
    Ok(())
}

async fn cmd_run(matches: &clap::ArgMatches) -> u8 {
    let Some(workspace_path) = matches.get_one::<String>("workspace") else {
        eprintln!("error: missing workspace argument");
        return 2;
    };
    let test_arg = matches.get_one::<String>("test");
    let suite_arg = matches.get_one::<String>("suite");
    let tag_arg = matches.get_one::<String>("tag");
    let env_arg = matches.get_one::<String>("env");
    let profile_arg = matches.get_one::<String>("profile");
    let data_arg = matches.get_one::<String>("data");
    let workers_arg = matches.get_one::<u32>("workers").copied();
    let record_video = matches.get_flag("record-video");
    let allow_scripts = matches.get_flag("allow-scripts");
    let verbose = matches.get_flag("verbose");
    let report_html = matches.get_one::<String>("report-html");
    let report_junit = matches.get_one::<String>("report-junit");
    let report_json = matches.get_one::<String>("report-json");

    let selectors = usize::from(test_arg.is_some())
        + usize::from(suite_arg.is_some())
        + usize::from(tag_arg.is_some());
    if selectors != 1 {
        eprintln!("error: specify exactly one of --test, --suite, or --tag");
        return 2;
    }

    let mut cli_overrides = BTreeMap::new();
    if let Some(vars) = matches.get_many::<String>("var") {
        for kv in vars {
            let Some((k, v)) = kv.split_once('=') else {
                eprintln!("error: invalid --var '{kv}'; expected KEY=VALUE");
                return 2;
            };
            cli_overrides.insert(k.trim().to_owned(), v.to_owned());
        }
    }

    let mut ws = match open_ws(workspace_path) {
        Ok(w) => w,
        Err(c) => return c,
    };

    let data_rows = if let Some(dp) = data_arg {
        match ws.load_data_file(dp) {
            Ok(rows) => rows,
            Err(e) => {
                eprintln!("error: failed loading data file '{dp}': {e}");
                return 2;
            }
        }
    } else {
        Vec::new()
    };

    // Secret store: keyring + NOJ_TEST_SECRET_* env vars
    let secrets: Arc<dyn noj_core::SecretStore> = Arc::new(ChainSecretStore::new(vec![
        Arc::new(KeyringSecretStore::new()),
        Arc::new(EnvSecretStore::from_process_env()),
    ]));

    let cancel = CancellationToken::new();
    let cancel_ctrlc = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_ctrlc.cancel();
        }
    });

    // Resolve profile (force headless=true unless explicitly set to false)
    let (profiles, default_prof) = ws.list_profiles();
    let chosen_profile_name = profile_arg.cloned().or(default_prof);
    let mut profile = match &chosen_profile_name {
        Some(n) => match profiles.iter().find(|(k, _)| k == n) {
            Some((_, p)) => p.clone(),
            None => {
                eprintln!("error: profile '{n}' is not defined in workspace");
                return 2;
            }
        },
        None => Profile::default(),
    };
    if profile.headless.is_none() {
        profile.headless = Some(true);
    }

    let detect_env = DetectEnv::from_process();
    let det = detect(&StdFileSystem, &detect_env);
    let wanted = profile.browser.as_deref().and_then(BrowserKind::from_name);
    let Some(found_browser) = det.choose(wanted).cloned() else {
        eprintln!("error: no compatible Chrome or Edge browser found");
        return 3;
    };

    let run_id = match new_run_id() {
        Ok(id) => id,
        Err(e) => {
            eprintln!("error: {e}");
            return 3;
        }
    };

    if let Some(test_path) = test_arg {
        let view = match ws.read_test(test_path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: cannot read test '{test_path}': {e}");
                return 2;
            }
        };
        if let Some(ro) = view.read_only {
            eprintln!(
                "error: test '{test_path}' has unsupported schemaVersion {} (supported {})",
                ro.found_version, ro.supported_version
            );
            return 2;
        }
        if let Some(t) = &view.test {
            if !allow_scripts && t.steps.iter().any(|s| s.action == ActionKind::Script) {
                eprintln!(
                    "error: test '{test_path}' contains script step(s); pass --allow-scripts to allow script execution"
                );
                return 2;
            }
        }
        let snap = match ws.run_snapshot_with_env(test_path, env_arg.map(String::as_str)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {e}");
                return 2;
            }
        };

        let driver: Arc<dyn BrowserDriver> = match wanted {
            Some(k @ (BrowserKind::Firefox | BrowserKind::Safari)) => {
                match noj_driver::webdriver::WebDriverDriver::launch(
                    k,
                    &profile,
                    snap.test_id_attribute.clone(),
                )
                .await
                {
                    Ok(d) => Arc::new(d),
                    Err(e) => {
                        eprintln!("error: WebDriver launch failed: {e}");
                        return 3;
                    }
                }
            }
            _ => {
                let process =
                    match BrowserProcess::launch(&found_browser, &profile, &detect_env).await {
                        Ok(p) => p,
                        Err(e) => {
                            eprintln!("error: browser launch failed: {e}");
                            return 3;
                        }
                    };
                match CdpDriver::connect_launched(
                    process,
                    snap.test_id_attribute.clone(),
                    Emulation::from_profile(&profile),
                )
                .await
                {
                    Ok(d) => Arc::new(d),
                    Err(e) => {
                        eprintln!("error: browser connection failed: {e}");
                        return 3;
                    }
                }
            }
        };

        let meta = RunMeta {
            run_id: run_id.clone(),
            kind: RunKind::Test,
            target: test_path.clone(),
            launched_from: LaunchedFrom::Cli,
            environment: snap.environment.clone(),
            profile: chosen_profile_name.clone(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            browser_name: found_browser.name.clone(),
            browser_version: found_browser
                .version
                .clone()
                .unwrap_or_else(|| "unknown".into()),
            settings_json: "{}".into(),
            test_id: snap.test.id.as_str().to_owned(),
            test_name: snap.test.name.clone(),
        };
        let recorder = ws.start_recording(meta).ok().flatten();
        let mut observers: Vec<Arc<dyn RunObserver>> = vec![Arc::new(CliObserver { verbose })];
        if let Some(r) = recorder.clone() {
            observers.push(r);
        }

        let ports = EnginePorts {
            driver,
            clock: Arc::new(SystemClock),
            tests: Arc::new(snap.test_source),
            elements: Arc::new(snap.element_source),
            fs: Arc::new(StdFileSystem),
            secrets,
        };
        let req = RunRequest {
            run_id: run_id.clone(),
            test_path: test_path.clone(),
            test: snap.test,
            selection: RunSelection::All,
            workspace_id: snap.workspace_id,
            cli_overrides,
            workspace_vars: snap.variables,
            env_vars: snap.env_vars,
            secret_env: snap
                .environment
                .unwrap_or_else(|| DEFAULT_SECRET_ENV.into()),
            secret_names: snap.secret_names,
            env_secret_names: snap.env_secret_names,
            data_rows,
            seed: None,
            locator_order: snap.locator_order,
            interactive: false,
            allow_scripts,
            pause_on_failure: false,
            video_mode: if record_video {
                noj_core::VideoMode::OnFailure
            } else {
                noj_core::VideoMode::Off
            },
            screenshot_mode: noj_core::ScreenshotMode::OnFailure,
            default_timeout_ms: snap.default_timeout_ms,
            workspace_root: snap.workspace_root,
        };
        let (handle, join) = noj_engine::start(ports, req, Arc::new(TeeObserver::new(observers)));
        let cancel_watch = cancel.clone();
        let stopper = tokio::spawn(async move {
            cancel_watch.cancelled().await;
            handle.stop();
        });
        let summary = match join.await {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: run panicked: {e}");
                return 3;
            }
        };
        stopper.abort();
        drop(recorder);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;

        if let Err(code) =
            export_requested_reports(&ws, &run_id, report_html, report_junit, report_json)
        {
            return code;
        }
        return match summary.status {
            RunStatus::Passed => 0,
            RunStatus::Failed => 1,
            RunStatus::Errored | RunStatus::Cancelled => 3,
        };
    }

    // Suite or tag execution
    let (suite_name, test_paths, setup, teardown, suite_env, suite_workers, fail_fast, retries) =
        if let Some(sname) = suite_arg {
            let suite = match ws.read_suite(sname) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: cannot read suite '{sname}': {e}");
                    return 2;
                }
            };
            let issues = validate_suite(&suite);
            if !issues.is_empty() {
                eprintln!("error: invalid suite '{sname}': {}", issues.join("; "));
                return 2;
            }
            let paths = match ws.resolve_suite_tests(&suite) {
                Ok(p) if !p.is_empty() => p,
                Ok(_) => {
                    eprintln!("error: suite '{sname}' matched zero tests");
                    return 2;
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    return 2;
                }
            };
            (
                suite.name,
                paths,
                suite.setup,
                suite.teardown,
                suite.environment,
                suite.workers.and_then(|w| w.requested_count()),
                suite.fail_fast.unwrap_or(false),
                suite.retries.unwrap_or(0),
            )
        } else {
            let Some(expr) = tag_arg else {
                eprintln!("error: missing --tag expression");
                return 2;
            };
            let summaries = match ws.list_tests() {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {e}");
                    return 2;
                }
            };
            let mut matched = Vec::new();
            for s in summaries {
                if let Ok(view) = ws.read_test(&s.path) {
                    if let Some(t) = view.test {
                        if match_tag_expression(expr, &t.tags) {
                            matched.push(s.path);
                        }
                    }
                }
            }
            if matched.is_empty() {
                eprintln!("error: tag expression '{expr}' matched zero tests");
                return 2;
            }
            (
                format!("tag:{expr}"),
                matched,
                None,
                None,
                None,
                None,
                false,
                0,
            )
        };

    let eff_env = env_arg.cloned().or(suite_env);
    let (env_vars, env_secrets, rate_limit) = if let Some(en) = &eff_env {
        match ws.read_environment(en) {
            Ok(ef) => {
                let mut v = ef.variables;
                if let Some(bu) = ef.base_url {
                    v.entry("base_url".to_owned()).or_insert(bu);
                }
                (v, ef.secrets, ef.login_rate_limit)
            }
            Err(e) => {
                eprintln!("error: cannot read environment '{en}': {e}");
                return 2;
            }
        }
    } else {
        (Default::default(), Default::default(), None)
    };

    let manifest = ws.manifest();
    let settings = manifest.and_then(|w| w.settings.as_ref());
    let default_timeout_ms = settings.and_then(|s| s.timeout_ms).unwrap_or(10_000);
    let test_id_attribute = settings
        .and_then(|s| s.test_id_attribute.clone())
        .unwrap_or_else(|| "data-testid".to_owned());
    let locator_order = resolve_locator_order(settings.and_then(|s| s.locator_order.as_deref()));

    let factory = Arc::new(CliDriverFactory {
        browser: found_browser,
        profile,
        env: detect_env,
        test_id_attribute,
    });
    let element_source = match FsElementSource::load(&StdFileSystem, ws.workspace_root()) {
        Ok(es) => es,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let suite_ports = SuitePorts {
        clock: Arc::new(SystemClock),
        tests: Arc::new(FsTestSource {
            fs: Arc::new(StdFileSystem),
            root: ws.workspace_root().clone(),
        }),
        elements: Arc::new(element_source),
        fs: Arc::new(StdFileSystem),
        secrets,
        resource_probe: Arc::new(SysResourceProbe),
    };
    let placeholder_test = match new_test_id() {
        Ok(id) => noj_core::Test::new(id, suite_name.clone()),
        Err(e) => {
            eprintln!("error: {e}");
            return 3;
        }
    };
    let base_request = RunRequest {
        run_id: run_id.clone(),
        test_path: String::new(),
        test: placeholder_test,
        selection: RunSelection::All,
        workspace_id: manifest.map(|w| w.id.clone()),
        cli_overrides,
        workspace_vars: manifest.map(|w| w.variables.clone()).unwrap_or_default(),
        env_vars,
        secret_env: eff_env.unwrap_or_else(|| DEFAULT_SECRET_ENV.into()),
        secret_names: manifest.map(|w| w.secrets.clone()).unwrap_or_default(),
        env_secret_names: env_secrets,
        data_rows,
        seed: None,
        locator_order,
        interactive: false,
        allow_scripts,
        pause_on_failure: false,
        video_mode: if record_video {
            noj_core::VideoMode::OnFailure
        } else {
            noj_core::VideoMode::Off
        },
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms,
        workspace_root: PathBuf::from(ws.canonical_root()),
    };
    let req = SuiteRequest {
        run_id: run_id.clone(),
        suite_name,
        test_paths,
        setup,
        teardown,
        requested_workers: workers_arg.or(suite_workers),
        fail_fast,
        retries,
        login_rate_limit: rate_limit,
        base_request,
    };

    let summary = run_suite(
        factory,
        suite_ports,
        req,
        Arc::new(CliObserver { verbose }),
        cancel,
    )
    .await;
    for w in &summary.warnings {
        eprintln!("warning: {w}");
    }
    match summary.status {
        RunStatus::Passed => 0,
        RunStatus::Failed => 1,
        RunStatus::Errored | RunStatus::Cancelled => 3,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let matches = match build_cli().try_get_matches() {
        Ok(m) => m,
        Err(e) => {
            let _ = e.print();
            let code = if e.use_stderr() { 2 } else { 0 };
            let killed = noj_driver::launch::kill_all();
            return ExitCode::from(final_code(code, killed));
        }
    };

    let code = match matches.subcommand() {
        Some(("list", sub)) => match sub.get_one::<String>("workspace") {
            Some(ws) => cmd_list(ws),
            None => 2,
        },
        Some(("validate", sub)) => match sub.get_one::<String>("workspace") {
            Some(ws) => cmd_validate(ws),
            None => 2,
        },
        Some(("run", sub)) => cmd_run(sub).await,
        _ => 2,
    };

    let killed = noj_driver::launch::kill_all();
    ExitCode::from(final_code(code, killed))
}

#[cfg(test)]
mod tests {
    use super::final_code;

    #[test]
    fn exit_code_table() {
        for (code, killed, want) in [(0, 0, 0), (0, 2, 3), (1, 2, 1), (2, 0, 2)] {
            assert_eq!(final_code(code, killed), want, "({code},{killed})");
        }
    }
}
