//! Injected recorder agent on real headless Chrome and Edge: which `RawEvent`s an interaction emits.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use noj_driver::port::{BrowserDriver, ClickKind};
use noj_driver::recorder::RawEvent;
use serde_json::json;
use support::{css, cx, each_browser, loc, one};

const PAGES: &[(&str, &str)] = &[(
    "/rec",
    r#"<body><form onsubmit="return false">
<input id="user" placeholder="User">
<input id="pw" type="password">
<button id="eye" type="button" onclick="document.getElementById('pw').type='text'">eye</button>
<input type="checkbox" id="chk">
<input type="file" id="f">
<input type="submit" id="go" value="Go">
</form><p id="echo">token tok-123</p><p id="split">tok-<b>123</b></p>"#,
)];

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
