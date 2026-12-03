use serde_json::{json, Value};

pub fn see(max_chars: usize, interactive: bool) -> String {
    format!(
        r#"(() => {{
        const root = document.querySelector('main,article,[role="main"]') || document.body;
        const text = Array.from((root?.innerText || '').replace(/\n{{3,}}/g, '\n\n').trim()).slice(0, {max_chars}).join('');
        const elements = [];
        if ({interactive}) {{
            document.querySelectorAll('[data-inertial-n]').forEach(el => el.removeAttribute('data-inertial-n'));
            const candidates = document.querySelectorAll('a[href],button,input:not([type="hidden"]),textarea,select,[contenteditable="true"],[role="button"],[role="link"],[role="textbox"],[tabindex]');
            for (const el of candidates) {{
                const rect = el.getBoundingClientRect();
                const style = getComputedStyle(el);
                if (!rect.width || !rect.height || style.display === 'none' || style.visibility === 'hidden' || el.closest('[inert],[aria-hidden="true"]')) continue;
                const index = elements.length + 1;
                const tag = el.tagName.toLowerCase();
                const role = el.getAttribute('role') || (tag === 'a' ? 'link' : tag === 'button' ? 'button' : tag === 'select' ? 'combobox' : el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : tag === 'input' || tag === 'textarea' || el.isContentEditable ? 'textbox' : 'element');
                const labelled = (el.getAttribute('aria-labelledby') || '').split(/\s+/).map(id => document.getElementById(id)?.textContent || '').join(' ');
                const label = (el.getAttribute('aria-label') || labelled.trim() || Array.from(el.labels || []).map(label => label.innerText).join(' ') || el.innerText || el.getAttribute('placeholder') || el.getAttribute('title') || el.getAttribute('alt') || '').replace(/\s+/g, ' ').trim();
                el.setAttribute('data-inertial-n', String(index));
                elements.push({{index, role, label}});
            }}
        }}
        return {{url: location.href, title: document.title, text, elements}};
    }})()"#
    )
}

pub fn click(index: u64) -> String {
    format!(
        r#"(() => {{ const el = document.querySelector('[data-inertial-n="{index}"]'); if (!el) throw new Error('Element index not found; run see --interactive again'); el.scrollIntoView({{block:'center',inline:'nearest'}}); el.focus(); el.click(); return true; }})()"#
    )
}

pub fn type_text(index: u64, text: &str) -> String {
    let text = serde_json::to_string(text).unwrap();
    format!(
        r#"(() => {{
        const el = document.querySelector('[data-inertial-n="{index}"]');
        if (!el) throw new Error('Element index not found; run see --interactive again');
        if (el.disabled || el.readOnly) throw new Error('Element is not editable');
        el.scrollIntoView({{block:'center',inline:'nearest'}});
        el.focus();
        const text = {text};
        if (el.isContentEditable) el.textContent = text;
        else {{
            const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : el.tagName === 'INPUT' ? HTMLInputElement.prototype : null;
            const setter = proto && Object.getOwnPropertyDescriptor(proto, 'value')?.set;
            if (!setter) throw new Error('Element is not an editable text field');
            setter.call(el, text);
        }}
        el.dispatchEvent(new InputEvent('input', {{bubbles:true,inputType:'insertText',data:text}}));
        el.dispatchEvent(new Event('change', {{bubbles:true}}));
        return true;
    }})()"#
    )
}

pub fn scroll(dy: i64) -> String {
    format!("(() => {{ window.scrollBy({{left:0,top:{dy},behavior:'instant'}}); return true; }})()")
}

pub fn wait_for(selector: &str, timeout: u64) -> String {
    let selector = serde_json::to_string(selector).unwrap();
    let timeout = timeout.min(i32::MAX as u64);
    format!(
        r#"new Promise((resolve, reject) => {{
        const selector = {selector};
        let observer, timer;
        const check = () => {{
            try {{
                if (document.querySelector(selector)) {{ observer?.disconnect(); clearTimeout(timer); resolve(true); return true; }}
            }} catch (error) {{ observer?.disconnect(); clearTimeout(timer); reject(error); return true; }}
            return false;
        }};
        if (check()) return;
        observer = new MutationObserver(check);
        observer.observe(document, {{subtree:true,childList:true,attributes:true}});
        timer = setTimeout(() => {{ observer.disconnect(); reject(new Error('Timed out waiting for ' + selector)); }}, {timeout});
        check();
    }})"#
    )
}

pub fn key_params(value: &str, key_up: bool) -> Value {
    let parts = value.split('+').collect::<Vec<_>>();
    let name = parts.last().copied().unwrap_or(value);
    let mut modifiers = 0;
    for part in &parts[..parts.len().saturating_sub(1)] {
        modifiers |= match part.to_ascii_lowercase().as_str() {
            "alt" => 1,
            "ctrl" | "control" => 2,
            "meta" | "win" | "super" => 4,
            "shift" => 8,
            _ => 0,
        };
    }
    let (key, code, virtual_key, text) = match name {
        "Enter" | "Return" => (
            "Enter".to_string(),
            "Enter".to_string(),
            13,
            "\r".to_string(),
        ),
        "Tab" => ("Tab".into(), "Tab".into(), 9, String::new()),
        "Escape" | "Esc" => ("Escape".into(), "Escape".into(), 27, String::new()),
        "Backspace" => ("Backspace".into(), "Backspace".into(), 8, String::new()),
        "Delete" => ("Delete".into(), "Delete".into(), 46, String::new()),
        "ArrowLeft" => (name.into(), name.into(), 37, String::new()),
        "ArrowUp" => (name.into(), name.into(), 38, String::new()),
        "ArrowRight" => (name.into(), name.into(), 39, String::new()),
        "ArrowDown" => (name.into(), name.into(), 40, String::new()),
        "Home" => (name.into(), name.into(), 36, String::new()),
        "End" => (name.into(), name.into(), 35, String::new()),
        "PageUp" => (name.into(), name.into(), 33, String::new()),
        "PageDown" => (name.into(), name.into(), 34, String::new()),
        "Space" | " " => (" ".into(), "Space".into(), 32, " ".into()),
        _ if name.len() == 1 && name.is_ascii() => {
            let key = if modifiers & 8 != 0 {
                name.to_ascii_uppercase()
            } else {
                name.to_string()
            };
            let upper = name.to_ascii_uppercase();
            let character = upper.as_bytes()[0];
            let code = if character.is_ascii_alphabetic() {
                format!("Key{upper}")
            } else if character.is_ascii_digit() {
                format!("Digit{upper}")
            } else {
                String::new()
            };
            (key.clone(), code, character as u32, key)
        }
        _ => (name.to_string(), name.to_string(), 0, String::new()),
    };
    let mut result = json!({"type": if key_up { "keyUp" } else { "keyDown" }, "key": key, "code": code, "modifiers": modifiers, "windowsVirtualKeyCode": virtual_key, "nativeVirtualKeyCode": virtual_key});
    if !key_up && modifiers & 7 == 0 && !text.is_empty() {
        result["text"] = json!(text);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_arguments_are_json_encoded() {
        let text = "a\"\\\n\u{2028}";
        assert!(type_text(3, text).contains(&serde_json::to_string(text).unwrap()));
        assert!(wait_for("[data-x=\"test\"]", 250).contains("250"));
        assert!(wait_for("body", u64::MAX).contains("2147483647"));
        assert!(see(17, true).contains(".slice(0, 17)"));
    }

    #[test]
    fn keyboard_events_preserve_modifiers_and_text() {
        let enter = key_params("Enter", false);
        assert_eq!(enter["windowsVirtualKeyCode"], 13);
        assert_eq!(enter["text"], "\r");
        let shortcut = key_params("Ctrl+Shift+a", false);
        assert_eq!(shortcut["modifiers"], 10);
        assert_eq!(shortcut["key"], "A");
        assert!(shortcut.get("text").is_none());
        assert_eq!(key_params("Enter", true)["type"], "keyUp");
    }
}
