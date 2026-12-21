//! Pure builders of `Input.dispatch*Event` parameters.

use crate::port::{ClickKind, DriverError, KeyPress};
use serde_json::{json, Value};

/// CDP modifier bitmask: Alt=1, Ctrl=2, Meta=4, Shift=8.
pub(crate) fn modifiers(k: &KeyPress) -> u32 {
    u32::from(k.alt) | u32::from(k.control) << 1 | u32::from(k.meta) << 2 | u32::from(k.shift) << 3
}

/// `(key, code, windowsVirtualKeyCode, text)` of a named key.
fn named(name: &str) -> Option<(&'static str, &'static str, u32, Option<&'static str>)> {
    Some(match name {
        "Enter" => ("Enter", "Enter", 13, Some("\r")),
        "Tab" => ("Tab", "Tab", 9, None),
        "Escape" => ("Escape", "Escape", 27, None),
        "Backspace" => ("Backspace", "Backspace", 8, None),
        "Delete" => ("Delete", "Delete", 46, None),
        "ArrowUp" => ("ArrowUp", "ArrowUp", 38, None),
        "ArrowDown" => ("ArrowDown", "ArrowDown", 40, None),
        "ArrowLeft" => ("ArrowLeft", "ArrowLeft", 37, None),
        "ArrowRight" => ("ArrowRight", "ArrowRight", 39, None),
        "Home" => ("Home", "Home", 36, None),
        "End" => ("End", "End", 35, None),
        "PageUp" => ("PageUp", "PageUp", 33, None),
        "PageDown" => ("PageDown", "PageDown", 34, None),
        "Space" => (" ", "Space", 32, Some(" ")),
        _ => return None,
    })
}

/// keyDown + keyUp for one key press (`Control+A`, `Enter`, `x`).
// ponytail: modifier keys themselves get no separate key events, only the modifier bits;
// add real Control/Shift keyDown/keyUp when a page listens for them.
pub(crate) fn key_events(k: &KeyPress) -> Result<Vec<Value>, DriverError> {
    let m = modifiers(k);
    let (key, code, vk, text): (String, String, u32, Option<String>) =
        if let Some((key, code, vk, text)) = named(&k.key) {
            (key.into(), code.into(), vk, text.map(Into::into))
        } else {
            let mut cs = k.key.chars();
            let (Some(c), None) = (cs.next(), cs.next()) else {
                return Err(DriverError::Unsupported(format!("unknown key {}", k.key)));
            };
            let (code, vk) = if c.is_ascii_alphabetic() {
                (
                    format!("Key{}", c.to_ascii_uppercase()),
                    u32::from(c.to_ascii_uppercase()),
                )
            } else if c.is_ascii_digit() {
                (format!("Digit{c}"), u32::from(c))
            } else {
                (String::new(), 0)
            };
            (c.to_string(), code, vk, Some(c.to_string()))
        };
    // Shortcuts (Ctrl/Alt/Meta) produce no text.
    let text = if m & 0b111 != 0 { None } else { text };
    let (down_type, text_field) = match &text {
        Some(t) => ("keyDown", Some(t.clone())),
        None => ("rawKeyDown", None),
    };
    let mut down = json!({
        "type": down_type, "modifiers": m, "key": key, "code": code,
        "windowsVirtualKeyCode": vk,
    });
    if let (Some(t), Some(o)) = (text_field, down.as_object_mut()) {
        o.insert("text".into(), Value::String(t));
    }
    let up = json!({
        "type": "keyUp", "modifiers": m, "key": key, "code": code,
        "windowsVirtualKeyCode": vk,
    });
    Ok(vec![down, up])
}

pub(crate) fn move_event(x: f64, y: f64) -> Value {
    json!({ "type": "mouseMoved", "x": x, "y": y })
}

/// mouseMoved, then one press/release pair per click (two for a double click).
pub(crate) fn click_events(x: f64, y: f64, kind: ClickKind) -> Vec<Value> {
    let (button, buttons) = match kind {
        ClickKind::Right => ("right", 2),
        ClickKind::Single | ClickKind::Double => ("left", 1),
    };
    let pairs = if kind == ClickKind::Double { 2 } else { 1 };
    let mut out = vec![move_event(x, y)];
    for n in 1..=pairs {
        out.push(json!({
            "type": "mousePressed", "x": x, "y": y, "button": button,
            "buttons": buttons, "clickCount": n,
        }));
        out.push(json!({
            "type": "mouseReleased", "x": x, "y": y, "button": button,
            "buttons": 0, "clickCount": n,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kp(key: &str) -> KeyPress {
        KeyPress {
            key: key.into(),
            ..KeyPress::default()
        }
    }

    #[test]
    fn enter_has_text() {
        let e = key_events(&kp("Enter")).unwrap();
        assert_eq!(e[0]["type"], "keyDown");
        assert_eq!(e[0]["text"], "\r");
        assert_eq!(e[0]["windowsVirtualKeyCode"], 13);
        assert_eq!(e[1]["type"], "keyUp");
    }

    #[test]
    fn control_a_is_raw_with_modifier_bit() {
        let k = KeyPress {
            control: true,
            ..kp("a")
        };
        let e = key_events(&k).unwrap();
        assert_eq!(e[0]["type"], "rawKeyDown");
        assert_eq!(e[0]["modifiers"], 2);
        assert_eq!(e[0]["code"], "KeyA");
        assert_eq!(e[0]["windowsVirtualKeyCode"], 65);
        assert!(e[0].get("text").is_none());
    }

    #[test]
    fn shift_keeps_text_and_all_bits_combine() {
        let k = KeyPress {
            shift: true,
            alt: true,
            meta: true,
            control: true,
            ..kp("x")
        };
        assert_eq!(modifiers(&k), 15);
        let e = key_events(&KeyPress {
            shift: true,
            ..kp("X")
        })
        .unwrap();
        assert_eq!(e[0]["text"], "X");
    }

    #[test]
    fn unknown_key_is_rejected() {
        assert!(key_events(&kp("Hyper")).is_err());
        assert!(key_events(&kp("")).is_err());
    }

    #[test]
    fn double_click_sends_two_pairs() {
        let e = click_events(1.0, 2.0, ClickKind::Double);
        let types: Vec<_> = e.iter().map(|v| v["type"].as_str().unwrap_or("")).collect();
        assert_eq!(
            types,
            [
                "mouseMoved",
                "mousePressed",
                "mouseReleased",
                "mousePressed",
                "mouseReleased"
            ]
        );
        assert_eq!(e[3]["clickCount"], 2);
    }

    #[test]
    fn right_click_uses_right_button() {
        let e = click_events(0.0, 0.0, ClickKind::Right);
        assert_eq!(e[1]["button"], "right");
        assert_eq!(e.len(), 3);
    }
}
