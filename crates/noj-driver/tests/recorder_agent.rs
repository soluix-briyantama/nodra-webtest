//! Injected recorder agent on real headless Chrome and Edge: which `RawEvent`s an interaction emits.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use noj_driver::port::{BrowserDriver, ClickKind};
use noj_driver::recorder::RawEvent;
use serde_json::json;
use support::{css, cx, each_browser, loc, one};

const PAGES: &[(&str, &str)] = &[
    (
        "/grid",
        r#"<body><div class="ag-root-wrapper" id="grid"><div class="ag-body-viewport">
<div class="ag-center-cols-viewport" id="hv" style="width:200px;overflow-x:auto"><div id="rows" style="width:1200px"></div></div>
</div></div><script>
const hv = document.getElementById('hv');
function render() {
  const first = Math.floor(hv.scrollLeft / 200);
  document.getElementById('rows').innerHTML = [1, 2].map((r) =>
    `<div class="ag-row" row-index="${r}" style="display:flex;margin-left:${first * 200}px">` +
    [first, first + 1].map((c) => `<div class="ag-cell" col-id="c${c}" style="width:200px;flex:none">r${r}c${c}</div>`).join('') +
    '</div>').join('');
}
hv.addEventListener('scroll', () => requestAnimationFrame(render));
render();
history.replaceState(null, '', '/grid.v(1)');
</script>"#,
    ),
    (
        "/date",
        r#"<body><div class="mat-datepicker-field"><input id="d" class="mat-datepicker-input">
<button type="button" class="mat-datepicker-toggle" id="open">open</button></div>
<div class="mat-datepicker-content" id="pop" hidden><div class="mat-calendar">
<div class="mat-calendar-header"><button type="button" id="next">next</button></div>
<button type="button" class="mat-calendar-body-cell" id="day" aria-label="January 15, 2027">15</button></div></div>
<div class="p-calendar"><input id="p"><div class="p-datepicker"><table><tr><td>
<span id="pday" data-date="2026-11-15">15</span></td></tr></table></div></div>
<script>
document.getElementById('open').onclick = () => { document.getElementById('pop').hidden = false; };
document.getElementById('day').onclick = () => {
  const d = document.getElementById('d');
  d.value = '2027-01-15';
  d.dispatchEvent(new Event('input', { bubbles: true }));
  document.getElementById('pop').hidden = true;
};
</script>"#,
    ),
    (
        "/rec",
        r#"<body><form onsubmit="return false">
<input id="user" placeholder="User">
<input id="pw" type="password">
<button id="eye" type="button" onclick="document.getElementById('pw').type='text'">eye</button>
<input type="checkbox" id="chk">
<input type="file" id="f">
<input type="submit" id="go" value="Go">
</form><p id="echo">token tok-123</p><p id="split">tok-<b>123</b></p>"#,
    ),
];

async fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<RawEvent>) -> Vec<serde_json::Value> {
    let mut got = Vec::new();
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
        got.push(serde_json::to_value(ev).unwrap());
    }
    got
}

#[test]
fn grid_cell_click_records_a_replayable_widget_hint() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/grid")).await.unwrap();
        let c = cx(8000);
        let mut rx = d.start_recording(&c).await.unwrap();
        let cell = one(&d, &css(r#"[row-index="2"] [col-id="c0"]"#)).await;
        d.click(&c, &cell, ClickKind::Single).await.unwrap();

        let got = drain(&mut rx).await;
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0]["widget"]["adapterId"], "ag-grid");
        let mut args = got[0]["widget"]["meta"].clone();
        assert_eq!(args["op"], "clickCell");
        assert_eq!(args["column"], "c0");
        assert_eq!(args["rowText"], "r2c0");

        d.click(&c, &cell, ClickKind::Right).await.unwrap();
        let item = one(
            &d,
            &loc(json!({"kind": "role", "role": "button", "name": "Assert URL contains"})),
        )
        .await;
        d.click(&c, &item, ClickKind::Single).await.unwrap();
        let assertion = drain(&mut rx).await;
        assert_eq!(assertion[0]["check"], "urlMatches");
        assert_eq!(assertion[0]["expected"], r"/grid\.v\(1\)");

        // A column that is not rendered yet is scrolled into existence.
        args["targetColumn"] = json!("c5");
        let grid = one(&d, &css("#grid")).await;
        let read = d
            .widget_op(&c, &grid, "ag-grid", "readCell", args)
            .await
            .unwrap();
        assert_eq!(read["value"], "r2c5");
    });
}

#[test]
fn date_pick_records_a_single_set_date() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/date")).await.unwrap();
        let c = cx(8000);
        let mut rx = d.start_recording(&c).await.unwrap();
        for sel in ["#open", "#next", "#day", "#pday"] {
            let e = one(&d, &css(sel)).await;
            d.click(&c, &e, ClickKind::Single).await.unwrap();
        }

        let got = drain(&mut rx).await;
        let picks: Vec<_> = got
            .iter()
            .map(|e| (&e["type"], &e["widget"]["meta"]))
            .collect();
        assert_eq!(
            picks,
            [
                (
                    &json!("click"),
                    &json!({"op": "setDate", "date": "2027-01-15"})
                ),
                (
                    &json!("click"),
                    &json!({"op": "setDate", "date": "2026-12-15"})
                ),
            ],
            "{got:?}"
        );
    });
}

#[test]
fn records_one_clean_event_per_interaction() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/rec")).await.unwrap();
        let c = cx(8000);
        let mut rx = d.start_recording(&c).await.unwrap();

        let user = one(&d, &css("#user")).await;
        for ch in ["b", "o", "b"] {
            d.type_text(&c, &user, ch).await.unwrap();
        }
        for sel in ["#eye", "#chk", "#go"] {
            let e = one(&d, &css(sel)).await;
            d.click(&c, &e, ClickKind::Single).await.unwrap();
        }
        let pw = one(&d, &css("#pw")).await;
        d.type_text(&c, &pw, "s3cr3t").await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hello.txt");
        std::fs::write(&file, "hi").unwrap();
        let f = one(&d, &css("#f")).await;
        d.upload(&c, &f, &[file.display().to_string()])
            .await
            .unwrap();
        d.click(&c, &user, ClickKind::Right).await.unwrap();
        let item = one(
            &d,
            &loc(json!({"kind": "role", "role": "button", "name": "Assert visible"})),
        )
        .await;
        d.click(&c, &item, ClickKind::Single).await.unwrap();

        let mut got = Vec::new();
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
            got.push(ev);
        }
        let kinds: Vec<String> = got
            .iter()
            .map(|e| {
                serde_json::to_value(e).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "input",
                "input",
                "input",
                "click",
                "check",
                "click",
                "passwordInput",
                "uploadFile",
                "insertAssertion"
            ]
        );
        let all = serde_json::to_string(&got).unwrap();
        assert!(!all.contains("s3cr3t"), "password leaked: {all}");
        let RawEvent::Input { candidates, .. } = &got[2] else {
            unreachable!()
        };
        assert!(
            candidates
                .iter()
                .all(|c| c.locator.extra.get("name").is_none()),
            "typed value used as accessible name: {candidates:?}"
        );
    });
}

#[test]
fn mask_values_hides_and_restores_and_legacy_css_key_resolves() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/rec")).await.unwrap();
        let c = cx(8000);
        let echo = one(&d, &loc(json!({"kind": "css", "selector": "#echo"}))).await;
        d.set_value_mask(&c, &["tok-123".to_owned()]).await.unwrap();
        let style = d.attribute(&c, &echo, "style").await.unwrap().unwrap();
        assert!(style.contains("opacity: 0"), "{style}");
        let split = one(&d, &css("#split")).await;
        let style = d.attribute(&c, &split, "style").await.unwrap().unwrap();
        assert!(style.contains("opacity: 0"), "{style}");
        d.set_value_mask(&c, &[]).await.unwrap();
        let style = d.attribute(&c, &echo, "style").await.unwrap().unwrap();
        assert!(!style.contains("opacity"), "{style}");
    });
}

/// The library the CRM Portal ships, with an icon trigger and no input.
#[test]
fn icon_only_multi_date_picker_records_a_single_set_date() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/site");
    let files: Vec<(String, String)> = [
        "datepicker-rmdp.html",
        "vendor/react.production.min.js",
        "vendor/react-dom.production.min.js",
        "vendor/react-date-object.js",
        "vendor/react-element-popper.min.js",
        "vendor/react-multi-date-picker.min.js",
        "vendor/react-multi-date-picker-icon.min.js",
    ]
    .iter()
    .map(|f| {
        let body = std::fs::read_to_string(dir.join(f)).unwrap();
        (format!("/{f}"), body)
    })
    .collect();
    let pages: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_str()))
        .collect();
    each_browser(&pages, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/datepicker-rmdp.html"))
            .await
            .unwrap();
        let c = cx(8000);
        let mut rx = d.start_recording(&c).await.unwrap();

        let icon = one(&d, &css("#day .rmdp-container svg")).await;
        d.click(&c, &icon, ClickKind::Single).await.unwrap();
        tokio::time::sleep(Duration::from_millis(800)).await;
        let day = one(
            &d,
            &css(".rmdp-day-picker .rmdp-week:nth-child(3) .rmdp-day:nth-child(3)"),
        )
        .await;
        d.click(&c, &day, ClickKind::Single).await.unwrap();

        let mut got = Vec::new();
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
            got.push(serde_json::to_value(&ev).unwrap());
        }
        let ops: Vec<&serde_json::Value> = got.iter().map(|e| &e["widget"]["meta"]["op"]).collect();
        assert!(
            ops.last().is_some_and(|op| *op == "setDate"),
            "no setDate: {got:?}"
        );
        assert_eq!(
            got.iter()
                .filter(|e| e["widget"]["meta"]["op"] == "setDate")
                .count(),
            1
        );
    });
}

#[test]
fn video_guard_hides_a_secret_typed_later_and_in_new_documents() {
    each_browser(PAGES, |env| async move {
        let d = env.driver().await;
        d.navigate(&cx(30_000), &env.a("/rec")).await.unwrap();
        let c = cx(8000);
        d.set_video_guard(&c, &["s3cr3t".to_owned()]).await.unwrap();
        for _ in 0..2 {
            let user = one(&d, &css("#user")).await;
            d.type_text(&c, &user, "s3cr3t").await.unwrap();
            let style = d.attribute(&c, &user, "style").await.unwrap().unwrap();
            assert!(style.contains("opacity(0)"), "{style}");
            d.navigate(&cx(30_000), &env.a("/rec")).await.unwrap();
        }
    });
}
