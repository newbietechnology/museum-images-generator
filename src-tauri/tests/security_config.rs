use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

fn load_json(relative_path: &str) -> Value {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let full_path = manifest_dir.join(relative_path);
    let raw = fs::read_to_string(&full_path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", full_path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|err| panic!("failed to parse {} as JSON: {err}", full_path.display()))
}

fn parse_csp_directives(csp: &str) -> BTreeMap<String, Vec<String>> {
    let mut directives = BTreeMap::new();
    for part in csp.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut tokens = trimmed.split_whitespace();
        let name = tokens
            .next()
            .expect("non-empty CSP directive must have a name")
            .to_ascii_lowercase();
        let sources: Vec<String> = tokens.map(ToString::to_string).collect();
        let previous = directives.insert(name.clone(), sources);
        assert!(
            previous.is_none(),
            "CSP must not declare duplicate directive '{name}'"
        );
    }
    directives
}

#[test]
fn capabilities_enforce_least_privilege_fs_dialog_and_opener_scopes() {
    let capability = load_json("capabilities/default.json");

    let windows: Vec<&str> = capability["windows"]
        .as_array()
        .expect("capabilities windows must be an array")
        .iter()
        .map(|w| w.as_str().expect("window entry must be a string"))
        .collect();
    assert_eq!(windows, vec!["main"]);

    let permissions = capability["permissions"]
        .as_array()
        .expect("capabilities permissions must be an array");

    let mut string_perms = BTreeSet::new();
    let mut fs_scope_allow: Option<Vec<String>> = None;
    let mut opener_url_allow: Option<Vec<String>> = None;
    let mut shell_execute_allow: Option<Vec<(String, bool, bool)>> = None;

    for entry in permissions {
        if let Some(id) = entry.as_str() {
            string_perms.insert(id.to_string());
        } else if let Some(obj) = entry.as_object() {
            let id = obj
                .get("identifier")
                .and_then(Value::as_str)
                .expect("object permission must declare string identifier");
            match id {
                "fs:scope" => {
                    let allow = obj
                        .get("allow")
                        .and_then(Value::as_array)
                        .expect("fs:scope must declare an allow array")
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .or_else(|| item.get("path").and_then(Value::as_str))
                                .expect("fs:scope allow entry must be a path string or {path}")
                                .to_string()
                        })
                        .collect();
                    fs_scope_allow = Some(allow);
                }
                "opener:allow-open-url" => {
                    let allow = obj
                        .get("allow")
                        .and_then(Value::as_array)
                        .expect("opener:allow-open-url must declare an allow array")
                        .iter()
                        .map(|item| {
                            item.get("url")
                                .and_then(Value::as_str)
                                .expect("opener allow entry must contain string url")
                                .to_string()
                        })
                        .collect();
                    opener_url_allow = Some(allow);
                }
                "shell:allow-execute" => {
                    let allow = obj
                        .get("allow")
                        .and_then(Value::as_array)
                        .expect("shell:allow-execute must declare an allow array")
                        .iter()
                        .map(|item| {
                            let name = item
                                .get("name")
                                .and_then(Value::as_str)
                                .expect("shell allow entry must contain string name")
                                .to_string();
                            let sidecar = item
                                .get("sidecar")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let args = item.get("args").and_then(Value::as_bool).unwrap_or(false);
                            (name, sidecar, args)
                        })
                        .collect();
                    shell_execute_allow = Some(allow);
                }
                other => {
                    panic!("unexpected object permission in capabilities/default.json: {other}")
                }
            }
        } else {
            panic!("permission entry must be a string or object");
        }
    }

    let forbidden = [
        "fs:default",
        "fs:allow-read-all",
        "fs:read-all",
        "fs:write-all",
        "fs:allow-write",
        "fs:allow-write-file",
        "fs:allow-write-text-file",
        "fs:allow-remove",
        "fs:allow-rename",
        "dialog:default",
        "opener:default",
        "opener:allow-open-path",
        "shell:default",
        "shell:allow-open",
        "shell:allow-execute",
        "shell:allow-spawn",
        "shell:allow-kill",
        "shell:allow-stdin-write",
    ];
    for perm in forbidden {
        assert!(
            !string_perms.contains(perm),
            "capabilities/default.json must not grant broad permission '{perm}'"
        );
    }

    let required = [
        "core:default",
        "dialog:allow-open",
        "dialog:allow-save",
        "opener:allow-reveal-item-in-dir",
        "fs:deny-default",
        "fs:allow-exists",
        "fs:allow-stat",
        "fs:allow-read-file",
        "fs:allow-read-dir",
    ];
    for perm in required {
        assert!(
            string_perms.contains(perm),
            "capabilities/default.json is missing required permission '{perm}'"
        );
    }

    let fs_allow = fs_scope_allow.expect("capabilities/default.json must define scoped fs:scope");
    let allowed_roots = ["$APPDATA", "$APPCACHE", "$APPCONFIG"];
    for scope_entry in &fs_allow {
        assert!(
            allowed_roots
                .iter()
                .any(|root| scope_entry == root || scope_entry.starts_with(&format!("{root}/"))),
            "fs:scope entry '{scope_entry}' is outside allowed app roots ($APPDATA, $APPCACHE, $APPCONFIG)"
        );
    }
    for required_scope in ["$APPDATA/**", "$APPCACHE/**", "$APPCONFIG/**"] {
        assert!(
            fs_allow.iter().any(|entry| entry == required_scope),
            "fs:scope must include '{required_scope}'"
        );
    }

    let opener_urls =
        opener_url_allow.expect("capabilities/default.json must scope opener:allow-open-url");
    assert_eq!(opener_urls, vec!["https://*".to_string()]);

    let shell_entries =
        shell_execute_allow.expect("capabilities/default.json must scope shell:allow-execute");
    assert_eq!(
        shell_entries,
        vec![
            ("binaries/yt-dlp".to_string(), true, false),
            ("binaries/ffmpeg".to_string(), true, false),
        ],
        "shell:allow-execute must strictly allow only yt-dlp and ffmpeg sidecars without arbitrary webview args"
    );
}

#[test]
fn tauri_conf_registers_ytdlp_and_lgpl_ffmpeg_external_bins() {
    let config = load_json("tauri.conf.json");
    let external_bins: Vec<&str> = config["bundle"]["externalBin"]
        .as_array()
        .expect("bundle.externalBin must be an array")
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .expect("bundle.externalBin entries must be strings")
        })
        .collect();
    assert_eq!(external_bins, vec!["binaries/yt-dlp", "binaries/ffmpeg"]);

    let manifest = load_json("resources/sidecar_manifest.json");
    let sidecars = manifest["sidecars"]
        .as_object()
        .expect("sidecar_manifest.json must contain a sidecars object");

    let ytdlp = &sidecars["yt-dlp"];
    assert_eq!(ytdlp["license"].as_str(), Some("Unlicense"));
    assert_eq!(
        ytdlp["target_binary"].as_str(),
        Some("yt-dlp-x86_64-pc-windows-msvc.exe")
    );
    assert_eq!(
        ytdlp["sha256"].as_str().map(str::len),
        Some(64),
        "yt-dlp manifest must pin a 64-char SHA-256 checksum"
    );

    let ffmpeg = &sidecars["ffmpeg"];
    assert_eq!(ffmpeg["license"].as_str(), Some("LGPL-3.0-or-later"));
    assert_eq!(
        ffmpeg["target_binary"].as_str(),
        Some("ffmpeg-x86_64-pc-windows-msvc.exe")
    );
    let ffmpeg_url = ffmpeg["url"]
        .as_str()
        .expect("ffmpeg manifest must declare a download URL")
        .to_ascii_lowercase();
    assert!(
        ffmpeg_url.contains("lgpl") && !ffmpeg_url.contains("-gpl"),
        "ffmpeg sidecar URL must strictly use an LGPL build: {ffmpeg_url}"
    );
    assert_eq!(
        ffmpeg["sha256"].as_str().map(str::len),
        Some(64),
        "ffmpeg manifest must pin a 64-char SHA-256 checksum"
    );
}

#[test]
fn tauri_conf_enforces_strict_csp_and_scoped_asset_protocol() {
    let config = load_json("tauri.conf.json");
    let security = &config["app"]["security"];

    let csp = security["csp"]
        .as_str()
        .expect("app.security.csp must be an explicit non-null string");
    assert!(!csp.trim().is_empty(), "app.security.csp must not be empty");

    let directives = parse_csp_directives(csp);

    assert_eq!(
        directives.get("default-src").map(Vec::as_slice),
        Some(&["'self'".to_string()][..])
    );
    assert_eq!(
        directives.get("script-src").map(Vec::as_slice),
        Some(&["'self'".to_string()][..]),
        "script-src must strictly allow only 'self' with no unsafe-eval, unsafe-inline, or remote hosts"
    );
    assert_eq!(
        directives.get("object-src").map(Vec::as_slice),
        Some(&["'none'".to_string()][..])
    );
    assert_eq!(
        directives.get("base-uri").map(Vec::as_slice),
        Some(&["'self'".to_string()][..])
    );
    assert_eq!(
        directives.get("frame-ancestors").map(Vec::as_slice),
        Some(&["'none'".to_string()][..])
    );
    assert_eq!(
        directives.get("form-action").map(Vec::as_slice),
        Some(&["'self'".to_string()][..])
    );

    let img_src = directives
        .get("img-src")
        .expect("CSP must declare img-src for local asset previews");
    for required in [
        "'self'",
        "asset:",
        "http://asset.localhost",
        "blob:",
        "data:",
    ] {
        assert!(
            img_src.iter().any(|src| src == required),
            "img-src must include '{required}'"
        );
    }
    assert!(
        !img_src
            .iter()
            .any(|src| src == "*" || src.starts_with("https:")),
        "img-src must not allow arbitrary remote hosts or wildcards"
    );

    let connect_src = directives
        .get("connect-src")
        .expect("CSP must declare connect-src for Tauri IPC");
    for required in ["'self'", "ipc:", "http://ipc.localhost"] {
        assert!(
            connect_src.iter().any(|src| src == required),
            "connect-src must include '{required}'"
        );
    }
    assert!(
        !connect_src
            .iter()
            .any(|src| src == "*" || src.starts_with("https:")),
        "connect-src must not allow arbitrary remote hosts or wildcards"
    );

    let style_src = directives
        .get("style-src")
        .expect("CSP must declare style-src");
    assert!(style_src.iter().any(|src| src == "'self'"));
    assert!(
        !style_src
            .iter()
            .any(|src| src == "*" || src.starts_with("http:") || src.starts_with("https:")),
        "style-src must not allow remote stylesheets"
    );

    let font_src = directives
        .get("font-src")
        .expect("CSP must declare font-src");
    assert!(font_src.iter().any(|src| src == "'self'"));
    assert!(
        !font_src
            .iter()
            .any(|src| src == "*" || src.starts_with("http:") || src.starts_with("https:")),
        "font-src must not allow remote fonts"
    );

    let asset_protocol = &security["assetProtocol"];
    assert_eq!(
        asset_protocol["enable"].as_bool(),
        Some(true),
        "app.security.assetProtocol.enable must be true for convertFileSrc previews"
    );
    let asset_scope: Vec<&str> = asset_protocol["scope"]
        .as_array()
        .expect("app.security.assetProtocol.scope must be an array")
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .expect("assetProtocol scope entries must be strings")
        })
        .collect();
    assert_eq!(asset_scope, vec!["$APPCACHE/**", "$APPDATA/**"]);
}
