//! L3 conformance of `CdpDriver` on real headless Chrome and Edge (every browser found).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::{Duration, Instant};

use noj_driver::cdp::CdpDriver;
use noj_driver::port::{
    Actionability, BrowserDriver, CallCtx, ClickKind, DriverError, ElementRef, FrameTarget,
    KeyPress, TabTarget,
};
use serde_json::json;
use support::{css, cx, each_browser, eventually, loc, one, Env};
use tokio_util::sync::CancellationToken;

const NEED_ALL: Actionability = Actionability {
    visible: true,
    enabled: true,
};

const PAGES: &[(&str, &str)] = &[
    ("/blank", "<title>blank page</title><p>hi</p>"),
    (
        "/actions",
        r#"<title>actions</title><body style="margin:0">
<button id="btn" data-testid="btn" onclick="out('clicked')">Click me</button>
<button id="dbl" ondblclick="out('double')">Double</button>
<button id="rt" oncontextmenu="out('right');return false">Right</button>
<div id="hov" style="width:80px;height:40px;background:#ccc" onmouseover="out('hovered')">hover</div>
<input id="txt" onkeydown="out('key:'+event.key)">
<select id="sel"><option value="v1">One</option><option value="v2">Two</option></select>
<input type="checkbox" id="chk">
<div style="height:3000px"></div>
<button id="far" onclick="out('far-clicked')">far</button>
<div id="vis"></div><div id="out"></div>
<script>
function out(t){document.getElementById('out').textContent=t}
new IntersectionObserver(function(e){if(e[0].isIntersecting)document.getElementById('vis').textContent='in-view'}).observe(document.getElementById('far'));
</script>"#,
    ),
    (
        "/overlay",
        r#"<body style="margin:0"><button id="under" onclick="document.getElementById('out').textContent='under-clicked'">Under</button>
<div id="ov" style="position:fixed;left:0;top:0;width:100%;height:100%;background:rgba(0,0,0,.1)"></div><div id="out"></div>
<script>setTimeout(function(){document.getElementById('ov').remove()},3000)</script>"#,
    ),
    (
        "/late",
        r#"<body><div id="host"></div><button id="never" disabled>never</button>
<script>
setTimeout(function(){
  var b=document.createElement('button');b.id='late';b.textContent='Late';b.disabled=true;b.style.display='none';
  document.getElementById('host').appendChild(b);
  setTimeout(function(){b.style.display='block'},300);
  setTimeout(function(){b.disabled=false;window.__ready=Date.now()},600);
},300);
</script>"#,
    ),
    (
        "/locators",
        r#"<body>
<button data-testid="save">Save it</button>
<button role="tab" aria-label="Settings tab">S</button>
<label for="em">Email address</label><input id="em">
<p>unique paragraph text</p>
<input placeholder="Search here">
<div class="box" id="boxed">box</div>
<div id="shost"></div>
<script>
var r=document.getElementById('shost').attachShadow({mode:'open'});
r.innerHTML='<button data-testid="inshadow">Shadow btn</button>';
</script>"#,
    ),
    (
        "/frames",
        r#"<body><iframe id="same" src="{A}/inner"></iframe><iframe id="cross" src="{B}/inner"></iframe>
<button id="top-btn">top</button>"#,
    ),
    ("/inner", r#"<body><button id="inner-btn">inner</button>"#),
    (
        "/tabs",
        r#"<body><button id="open" onclick="window.open('{A}/tab2')">open</button>"#,
    ),
    ("/tab2", "<title>second tab</title><p id=\"t2\">tab two</p>"),
    (
        "/dialogs",
        r#"<body><button id="al" onclick="alert('a');out('alerted')">al</button>
<button id="co" onclick="out('confirm:'+confirm('sure?'))">co</button>
<button id="pr" onclick="out('prompt:'+prompt('name?','def'))">pr</button><div id="out"></div>
<script>function out(t){document.getElementById('out').textContent=t}</script>"#,
    ),
    (
        "/upload",
        r#"<body><input type="file" id="f" onchange="document.getElementById('out').textContent=this.files[0].name+':'+this.files.length"><div id="out"></div>"#,
    ),
    (
        "/evidence",
        r#"<body><p id="p">evidence</p>
<script>console.error('boom');fetch('/missing-resource').catch(function(){});</script>"#,
    ),
    (
        "/hang",
        r#"<body><button id="h" onclick="while(true){}">hang</button>"#,
    ),
    (
        "/idle",
        r#"<body><script>fetch('/slow').then(function(r){return r.text()}).then(function(){document.title='done'})</script>"#,
    ),
];

async fn expect_text(d: &CdpDriver, sel: &str, want: &str) {
    let want = want.to_owned();
    eventually(&format!("{sel} text == {want}"), || async {
        let m = d.query(&cx(5000), &css(sel)).await.ok()?;
        let e = m.element?;
        let t = d.describe(&cx(5000), &e).await.ok()?.text;
        (t == want).then_some(())
    })
    .await;
}

async fn goto(env: &Env, d: &CdpDriver, path: &str) {
    d.navigate(&cx(30_000), &env.a(path))
        .await
        .expect("navigate");
}

#[test]
fn attach_navigate_close() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/blank").await;
        assert_eq!(d.current_url(&cx(5000)).await.unwrap(), env.a("/blank"));
        assert_eq!(d.title(&cx(5000)).await.unwrap(), "blank page");
        d.close(&cx(5000)).await.unwrap();
        assert!(env.browser.alive(), "browser must survive close");
    });
}

#[test]
fn actions_land_on_the_intended_element() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/actions").await;
        let c = cx(5000);
        for (sel, kind, want) in [
            ("#btn", ClickKind::Single, "clicked"),
            ("#dbl", ClickKind::Double, "double"),
            ("#rt", ClickKind::Right, "right"),
        ] {
            let e = one(&d, &css(sel)).await;
            d.wait_actionable(&c, &e, NEED_ALL).await.unwrap();
            d.click(&c, &e, kind)
                .await
                .unwrap_or_else(|er| panic!("click {sel}: {er:?}"));
            expect_text(&d, "#out", want).await;
        }
        let hov = one(&d, &css("#hov")).await;
        d.hover(&c, &hov).await.unwrap();
        expect_text(&d, "#out", "hovered").await;

        let txt = one(&d, &css("#txt")).await;
        d.type_text(&c, &txt, "ab").await.unwrap();
        d.type_text(&c, &txt, "cd").await.unwrap();
        assert_eq!(
            d.describe(&c, &txt).await.unwrap().value.as_deref(),
            Some("abcd")
        );
        d.press_key(
            &c,
            &KeyPress {
                key: "Enter".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        expect_text(&d, "#out", "key:Enter").await;
        d.clear(&c, &txt).await.unwrap();
        assert_eq!(
            d.describe(&c, &txt).await.unwrap().value.as_deref(),
            Some("")
        );

        let sel = one(&d, &css("#sel")).await;
        d.select_option(&c, &sel, "v2").await.unwrap();
        assert_eq!(
            d.describe(&c, &sel).await.unwrap().value.as_deref(),
            Some("v2")
        );
        d.select_option(&c, &sel, "One").await.unwrap();
        assert_eq!(
            d.describe(&c, &sel).await.unwrap().value.as_deref(),
            Some("v1")
        );

        let chk = one(&d, &css("#chk")).await;
        d.set_checked(&c, &chk, true).await.unwrap();
        assert_eq!(d.describe(&c, &chk).await.unwrap().checked, Some(true));
        d.set_checked(&c, &chk, false).await.unwrap();
        assert_eq!(d.describe(&c, &chk).await.unwrap().checked, Some(false));
        assert_eq!(
            d.set_checked(&c, &btn_ref(&d).await, true).await,
            Err(DriverError::Unsupported("not checkable".into()))
        );

        let far = one(&d, &css("#far")).await;
        d.scroll_into_view(&c, &far).await.unwrap();
        expect_text(&d, "#vis", "in-view").await;
        d.click(&c, &far, ClickKind::Single).await.unwrap();
        expect_text(&d, "#out", "far-clicked").await;
    });
}

async fn btn_ref(d: &CdpDriver) -> ElementRef {
    one(d, &css("#btn")).await
}

#[test]
fn hit_test_reports_obscured_then_succeeds_when_overlay_leaves() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/overlay").await;
        // A Detached reply means the page agent was replaced under the element id (late navigation
        // settling on a slow runner): resolve the element again, as the engine does.
        let mut e = one(&d, &css("#under")).await;
        let mut first = d.click(&cx(5000), &e, ClickKind::Single).await;
        for _ in 0..3 {
            if first != Err(DriverError::Detached) {
                break;
            }
            e = one(&d, &css("#under")).await;
            first = d.click(&cx(5000), &e, ClickKind::Single).await;
        }
        assert_eq!(
            first,
            Err(DriverError::Obscured),
            "overlay still present: click must be Obscured"
        );
        let start = Instant::now();
        eventually("click succeeds after the overlay leaves", || async {
            d.click(&cx(5000), &e, ClickKind::Single).await.ok()
        })
        .await;
        assert!(start.elapsed() < Duration::from_secs(10));
        expect_text(&d, "#out", "under-clicked").await;
    });
}

#[test]
fn actionability_waits_for_late_appearance_visibility_enable_and_stability() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/late").await;
        let started = Instant::now();
        let e = eventually("late button appears", || async {
            d.query(&cx(5000), &css("#late")).await.ok()?.element
        })
        .await;
        d.wait_actionable(&cx(8000), &e, NEED_ALL).await.unwrap();
        let info = d.describe(&cx(5000), &e).await.unwrap();
        assert!(
            info.visible && info.enabled,
            "returned before actionable: {info:?}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(500),
            "returned after {:?}, before the button was enabled (~600 ms after appearing)",
            started.elapsed()
        );
        let never = one(&d, &css("#never")).await;
        let t = Instant::now();
        let r = d.wait_actionable(&cx(500), &never, NEED_ALL).await;
        assert!(
            matches!(r, Err(DriverError::NotActionable(ref why)) if why.contains("enabled")),
            "{r:?}"
        );
        assert!(
            t.elapsed() < Duration::from_millis(1500),
            "took {:?}",
            t.elapsed()
        );
    });
}

#[test]
fn locator_kinds_testid_role_label_text_placeholder_css_xpath_and_shadow() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/locators").await;
        for l in [
            loc(json!({"kind": "testid", "value": "save"})),
            loc(json!({"kind": "role", "role": "tab", "name": "settings"})),
            loc(json!({"kind": "role", "role": "button", "name": "Save it", "exact": true})),
            loc(json!({"kind": "label", "value": "Email address"})),
            loc(json!({"kind": "text", "value": "unique paragraph"})),
            loc(json!({"kind": "placeholder", "value": "Search here"})),
            css(".box"),
            loc(json!({"kind": "xpath", "value": "//div[@id='boxed']"})),
            loc(json!({"kind": "testid", "value": "inshadow"})),
            css("button[data-testid=inshadow]"),
        ] {
            let m = d.query(&cx(5000), &l).await.unwrap();
            assert_eq!(m.count, 1, "locator {l:?} count");
            assert!(m.element.is_some());
        }
        let none = d.query(&cx(5000), &css(".nope")).await.unwrap();
        assert_eq!((none.count, none.element), (0, None));
        let many = d.query(&cx(5000), &css("button")).await.unwrap();
        assert!(many.count >= 3, "{many:?}");
    });
}

#[test]
fn same_origin_and_cross_origin_iframes() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/frames").await;
        let c = cx(8000);
        for id in ["#same", "#cross"] {
            d.switch_frame(&c, FrameTarget::Top).await.unwrap();
            let fr = one(&d, &css(id)).await;
            d.switch_frame(&c, FrameTarget::Element(fr))
                .await
                .unwrap_or_else(|e| panic!("enter {id}: {e:?}"));
            let inner = eventually(&format!("inner button in {id}"), || async {
                d.query(&cx(3000), &css("#inner-btn")).await.ok()?.element
            })
            .await;
            d.click(&c, &inner, ClickKind::Single)
                .await
                .unwrap_or_else(|e| panic!("click in {id}: {e:?}"));
            assert_eq!(
                d.query(&c, &css("#top-btn")).await.unwrap().count,
                0,
                "{id}: top DOM visible inside frame"
            );
            d.switch_frame(&c, FrameTarget::Parent).await.unwrap();
            assert_eq!(
                d.query(&c, &css("#top-btn")).await.unwrap().count,
                1,
                "{id}: parent did not return to top"
            );
        }
    });
}

#[test]
fn new_tab_switch_by_latest_index_and_url() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/tabs").await;
        let c = cx(8000);
        let open = one(&d, &css("#open")).await;
        d.click(&c, &open, ClickKind::Single).await.unwrap();
        eventually("latest tab is tab2", || async {
            d.switch_tab(&cx(3000), TabTarget::Latest).await.ok()?;
            let u = d.current_url(&cx(3000)).await.ok()?;
            u.ends_with("/tab2").then_some(())
        })
        .await;
        assert_eq!(d.query(&c, &css("#t2")).await.unwrap().count, 1);
        d.switch_tab(&c, TabTarget::Index(0)).await.unwrap();
        assert!(d.current_url(&c).await.unwrap().ends_with("/tabs"));
        d.switch_tab(&c, TabTarget::UrlContains("tab2".into()))
            .await
            .unwrap();
        assert!(d.current_url(&c).await.unwrap().ends_with("/tab2"));
        assert_eq!(
            d.switch_tab(&c, TabTarget::UrlContains("no-such-tab".into()))
                .await,
            Err(DriverError::NotFound)
        );
    });
}

#[test]
fn dialogs_alert_confirm_prompt_accept_and_dismiss() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/dialogs").await;
        let c = cx(8000);
        let click = |sel: &'static str| {
            let d = &d;
            async move {
                let e = one(d, &css(sel)).await;
                d.click(&cx(8000), &e, ClickKind::Single)
                    .await
                    .unwrap_or_else(|er| panic!("click {sel}: {er:?}"));
            }
        };
        d.arm_dialog(&c, true, None).await.unwrap();
        click("#al").await;
        expect_text(&d, "#out", "alerted").await;
        d.arm_dialog(&c, true, None).await.unwrap();
        click("#co").await;
        expect_text(&d, "#out", "confirm:true").await;
        d.arm_dialog(&c, false, None).await.unwrap();
        click("#co").await;
        expect_text(&d, "#out", "confirm:false").await;
        d.arm_dialog(&c, true, Some("Ada".into())).await.unwrap();
        click("#pr").await;
        expect_text(&d, "#out", "prompt:Ada").await;
        d.arm_dialog(&c, false, Some("ignored".into()))
            .await
            .unwrap();
        click("#pr").await;
        expect_text(&d, "#out", "prompt:null").await;
    });
}

#[test]
fn upload_file() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        goto(&env, &d, "/upload").await;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hello.txt");
        std::fs::write(&file, "hi").unwrap();
        let e = one(&d, &css("#f")).await;
        d.upload(&cx(8000), &e, &[file.display().to_string()])
            .await
            .unwrap();
        expect_text(&d, "#out", "hello.txt:1").await;
    });
}

#[test]
fn evidence_screenshot_is_png_console_and_network_errors() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        let caps = d.capabilities();
        assert!(caps.console_capture && caps.network_capture);
        let mark = d.diagnostics_mark();
        goto(&env, &d, "/evidence").await;
        let diag = eventually("console error and 404 captured", || async {
            let g = d.diagnostics_since(&cx(5000), mark).await.ok()?;
            (!g.console_errors.is_empty() && !g.network_failures.is_empty()).then_some(g)
        })
        .await;
        assert!(
            diag.console_errors.iter().any(|e| e.text.contains("boom")),
            "{diag:?}"
        );
        assert!(
            diag.network_failures
                .iter()
                .any(|n| n.url.contains("missing-resource") && n.status == Some(404)),
            "{diag:?}"
        );
        let b64 = d.screenshot_png_base64(&cx(8000)).await.unwrap();
        assert!(
            b64.starts_with("iVBORw0KGgo"),
            "not a PNG: {}",
            &b64[..b64.len().min(20)]
        );
        let p = one(&d, &css("#p")).await;
        let snip = d.dom_snippet(&cx(5000), &p).await.unwrap();
        assert!(snip.contains("evidence") && snip.len() <= 2000, "{snip}");
        assert_eq!(
            d.attribute(&cx(5000), &p, "id").await.unwrap().as_deref(),
            Some("p")
        );
    });
}

/// Clicks #h until the page is really stuck in its handler (a query then fails). A single click can
/// be lost (Detached or Obscured while the page settles on a slow runner), so it is repeated.
async fn hang_page(d: &CdpDriver) {
    eventually("page is stuck in the click handler", || async {
        if let Ok(m) = d.query(&cx(500), &css("#h")).await {
            if let Some(h) = m.element {
                let _ = d.click(&cx(1000), &h, ClickKind::Single).await;
            }
        }
        d.query(&cx(500), &css("#h")).await.is_err().then_some(())
    })
    .await;
}

#[test]
fn hung_page_call_times_out_and_browser_kill_errors_the_call() {
    each_browser(PAGES, |env| async move {
        // Part 1: a page stuck in a click handler; the next call must return within deadline + 1 s.
        let d = env.driver().await;
        goto(&env, &d, "/hang").await;
        hang_page(&d).await;
        let t = Instant::now();
        let r = d.query(&cx(1000), &css("#h")).await;
        assert!(
            matches!(r, Err(DriverError::Timeout)),
            "expected Timeout, got {r:?}"
        );
        assert!(
            t.elapsed() < Duration::from_millis(2000),
            "Timeout took {:?}",
            t.elapsed()
        );

        // Part 2: kill the browser while a call is in flight.
        let d2 = std::sync::Arc::new(env.driver().await);
        goto(&env, &d2, "/hang").await;
        hang_page(&d2).await;
        let d3 = d2.clone();
        let call = tokio::spawn(async move {
            let cx = CallCtx {
                deadline: Duration::from_secs(10),
                cancel: CancellationToken::new(),
            };
            d3.query(&cx, &css("#h")).await
        });
        // Let the call reach the browser before killing it; there is no event for "request sent".
        tokio::time::sleep(Duration::from_millis(300)).await;
        let t = Instant::now();
        env.browser.kill();
        let r = tokio::time::timeout(Duration::from_secs(12), call)
            .await
            .expect("call returned")
            .unwrap();
        assert!(
            matches!(
                r,
                Err(DriverError::BrowserGone) | Err(DriverError::Protocol(_))
            ),
            "expected BrowserGone/Protocol, got {r:?}"
        );
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "took {:?}",
            t.elapsed()
        );
    });
}

#[test]
fn close_leaves_the_browser_and_removes_only_its_tab() {
    each_browser(PAGES, |env| async move {
        env.browser.open_foreign_tab();
        let baseline = env.browser.page_targets().len();
        assert!(baseline >= 1);
        let d = env.driver().await;
        goto(&env, &d, "/blank").await;
        assert_eq!(env.browser.page_targets().len(), baseline + 1);
        d.close(&cx(5000)).await.unwrap();
        eventually("target count back to baseline", || async {
            (env.browser.page_targets().len() == baseline).then_some(())
        })
        .await;
        assert!(env.browser.alive());
    });
}

#[test]
fn network_idle() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(10_000), &env.a("/idle")).await.unwrap();
        let t = Instant::now();
        d.wait_network_idle(&cx(10_000), Duration::from_millis(300))
            .await
            .unwrap();
        assert!(
            env.site.requests().iter().any(|r| r == "a /slow"),
            "{:?}",
            env.site.requests()
        );
        assert_eq!(
            d.title(&cx(5000)).await.unwrap(),
            "done",
            "idle returned before /slow finished ({:?})",
            t.elapsed()
        );
        // Already idle: returns after about the quiet window.
        let t = Instant::now();
        d.wait_network_idle(&cx(5000), Duration::from_millis(200))
            .await
            .unwrap();
        assert!(t.elapsed() < Duration::from_secs(3));
    });
}

#[test]
fn attach_via_http_endpoint() {
    each_browser(PAGES, |env| async move {
        let d = noj_driver::cdp::CdpDriver::connect(noj_driver::cdp::CdpConfig {
            endpoint: env.browser.http_endpoint.clone(),
            test_id_attribute: "data-testid".into(),
        })
        .await
        .unwrap_or_else(|e| {
            panic!(
                "{}: connect via http endpoint failed: {e}",
                env.browser.name
            )
        });
        d.close(&cx(5000)).await.unwrap();
    });
}
