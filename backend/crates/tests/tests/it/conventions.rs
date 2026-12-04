//! Source scans for rules a missed code review would break. Each test names
//! the rule and the file that broke it.

use std::{
    fs,
    path::{Path, PathBuf},
};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// (path relative to `crates/`, contents) for every `.rs` file under `crate_name/src`.
fn sources(crate_name: &str) -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = crates_dir();
    let mut files = Vec::new();
    walk(&root.join(crate_name).join("src"), &mut files);
    assert!(!files.is_empty(), "no sources found for {crate_name}");
    files
        .into_iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, fs::read_to_string(&p).unwrap())
        })
        .collect()
}

/// Lines (1-based) containing `needle`, ignoring `//` comment lines.
fn hits(src: &str, needle: &str) -> Vec<usize> {
    src.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//") && l.contains(needle))
        .map(|(i, _)| i + 1)
        .collect()
}

fn assert_absent(crate_names: &[&str], needles: &[&str], allowed_files: &[&str], why: &str) {
    let files: Vec<(String, String)> = crate_names.iter().flat_map(|n| sources(n)).collect();
    assert_absent_in(&files, needles, allowed_files, why);
}

/// `assert_absent` over files already read (a sub-folder, or with test code
/// blanked).
fn assert_absent_in(
    files: &[(String, String)],
    needles: &[&str],
    allowed_files: &[&str],
    why: &str,
) {
    let mut found = Vec::new();
    for (file, src) in files {
        if allowed_files.contains(&file.as_str()) {
            continue;
        }
        for needle in needles {
            for line in hits(src, needle) {
                found.push(format!("{file}:{line} uses `{needle}`"));
            }
        }
    }
    assert!(found.is_empty(), "{why}\n{}", found.join("\n"));
}

#[test]
fn inner_layers_name_no_framework_or_driver() {
    assert_absent(
        &["domain", "application"],
        &[
            "sea_orm::",
            "jsonwebtoken::",
            "bcrypt::",
            "lettre::",
            "tower::",
            "tower_http::",
            "tera::",
            "image::",
            "object_store::",
        ],
        &[],
        "domain/application must reach infrastructure only through port and repository traits",
    );
    // axum is allowed in exactly one place: the feature-gated error impls.
    assert_absent(
        &["domain", "application"],
        &["axum::"],
        &["domain/src/error.rs"],
        "axum outside domain's feature-gated error module",
    );
}

#[test]
fn only_infrastructure_names_drivers() {
    assert_absent(
        &["web"],
        &["jsonwebtoken::", "bcrypt::", "lettre::", "image::", "object_store::"],
        &[],
        "the web layer must use the TokenService/PasswordHasher/EmailService/ImageProcessor/FileStorage ports",
    );
}

#[test]
fn environment_is_read_only_in_startup() {
    assert_absent(
        &["domain", "application", "infrastructure", "web"],
        &["std::env::var", "env::var("],
        &["web/src/startup.rs"],
        "configuration must be read in startup.rs and passed in, so tests can supply it",
    );
}

#[test]
fn handlers_use_the_coded_extractors() {
    // axum's own extractors reject with plain-text bodies that bypass the
    // localised error renderer.
    assert_absent(
        &["web"],
        &[
            "Json(req): Json<",
            ": Path<",
            ": Query<",
            "Option<Json<",
            ": Multipart",
            ": Form<",
        ],
        &[],
        "use ApiJson/ApiPath/ApiQuery/ApiMultipart/ApiForm from web::extract",
    );
}

#[test]
fn handlers_build_no_ad_hoc_error_responses() {
    assert_absent(
        &["web"],
        &[
            "StatusCode::BAD_REQUEST",
            "StatusCode::UNAUTHORIZED",
            "StatusCode::FORBIDDEN",
            "StatusCode::NOT_FOUND",
            "StatusCode::CONFLICT",
            "StatusCode::INTERNAL_SERVER_ERROR",
            "StatusCode::TOO_MANY_REQUESTS",
            "json!(",
        ],
        &[],
        "return a domain::Error with a code; the renderer picks status and text",
    );
}

#[test]
fn queries_are_built_never_written_as_sql() {
    // Every query is built from entities and the typed names in
    // `infrastructure::sql` (PostGIS calls, casts, output aliases), so a typo
    // is a compile error, not a runtime one. (A `?` in hand-written custom
    // SQL was once left unbound and broke geo search, saving a location and
    // the login lockout.)
    assert_absent(
        &["infrastructure", "web", "application"],
        &[
            "Expr::cust",
            "cust_with_values",
            "cust_with_exprs",
            "Statement::from_s",
            "execute_unprepared",
            "Alias::new(",
            "query_one(",
            "query_all(",
        ],
        &[],
        "build the query with sea-query and the names in infrastructure::sql",
    );
}

#[test]
fn migrations_are_built_never_written_as_sql() {
    // The migrations use the schema builder and the typed names of
    // `migration::schema`; only that module assembles the few statements
    // sea-query cannot (named checks, operator-class indexes, triggers).
    assert_absent(
        &["../migration"],
        &[
            "execute_unprepared",
            "Statement::from_s",
            "Expr::cust",
            "Alias::new(",
            "include_str!(",
        ],
        &["../migration/src/schema.rs"],
        "build the DDL with the schema builder and migration::schema",
    );
}

#[test]
fn time_is_never_read_in_the_local_zone() {
    assert_absent(
        &["domain", "application", "infrastructure", "web"],
        &["Local::now", "chrono::Local"],
        &[],
        "instants are DateTime<Utc>; the server's zone is not the user's",
    );
}

#[test]
fn every_lint_free_crate_opts_into_workspace_lints() {
    for name in ["domain", "application", "infrastructure", "web"] {
        let manifest = fs::read_to_string(crates_dir().join(name).join("Cargo.toml")).unwrap();
        assert!(
            manifest.contains("[lints]\nworkspace = true"),
            "{name}/Cargo.toml must opt into [workspace.lints]"
        );
    }
    let migration = fs::read_to_string(crates_dir().join("../migration/Cargo.toml")).unwrap();
    assert!(
        migration.contains("[lints]\nworkspace = true"),
        "migration/Cargo.toml must opt into [workspace.lints]"
    );
}

#[test]
fn third_party_versions_live_in_the_workspace() {
    // A version pinned in a member drifts from the rest of the workspace.
    for name in ["domain", "application", "infrastructure", "web", "tests"] {
        let manifest = fs::read_to_string(crates_dir().join(name).join("Cargo.toml")).unwrap();
        for line in manifest.lines() {
            let line = line.trim();
            let is_dep_line =
                line.contains('=') && !line.starts_with('#') && !line.starts_with('[');
            if is_dep_line && line.contains("version") && !line.contains("workspace") {
                panic!("{name}/Cargo.toml pins a version outside [workspace.dependencies]: {line}");
            }
        }
    }
}

// ── Templates ────────────────────────────────────────────────────────────────

fn templates() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let root = crates_dir().join("web").join("templates");
    let mut files = Vec::new();
    walk(&root, &mut files);
    assert!(!files.is_empty(), "no templates found");
    files
        .into_iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, fs::read_to_string(&p).unwrap())
        })
        .collect()
}

fn template_violations(pattern: &str, why: &str) {
    let re = regex::Regex::new(pattern).unwrap();
    let found: Vec<String> = templates()
        .iter()
        .flat_map(|(file, src)| {
            src.lines()
                .enumerate()
                .filter(|(_, l)| re.is_match(l))
                .map(move |(i, l)| format!("{file}:{}: {}", i + 1, l.trim()))
        })
        .collect();
    assert!(found.is_empty(), "{why}\n{}", found.join("\n"));
}

#[test]
fn templates_are_html_so_tera_escapes_them() {
    // Tera autoescapes by file extension; a .txt or .j2 template would render
    // user text unescaped.
    for (file, _) in templates() {
        assert!(
            file.ends_with(".html"),
            "{file}: templates must end in .html"
        );
    }
}

#[test]
fn templates_use_tera_comments() {
    template_violations("<!--", "HTML comments ship to the browser; use {# #}");
}

#[test]
fn templates_never_mark_output_safe() {
    template_violations(
        r"\|\s*safe\b",
        "`| safe` disables escaping; render HTML through a macro instead",
    );
}

#[test]
fn templates_have_no_inline_styles() {
    template_violations(
        r#"\sstyle\s*="#,
        "the page CSP is style-src 'self'; inline style attributes are blocked",
    );
}

#[test]
fn template_attributes_are_quoted() {
    // The escaper leaves `/`, `=` and spaces alone, which is only safe inside
    // a quoted attribute value.
    template_violations(
        r"=\s*\{\{",
        "quote every attribute: href=\"{{ x }}\", never href={{ x }}",
    );
}

#[test]
fn alpine_attributes_name_registered_members_only() {
    // The CSP build cannot evaluate expressions; `@click="open = !open"` would
    // fail silently in the browser.
    let attr = regex::Regex::new(r#"\s(x-[a-z:.-]+|@[a-z.:-]+|:[a-z-]+)="([^"]*)""#).unwrap();
    let ident = regex::Regex::new(r"^[A-Za-z_$][A-Za-z0-9_.$]*$").unwrap();
    let mut found = Vec::new();
    for (file, src) in templates() {
        for cap in attr.captures_iter(&src) {
            let (name, value) = (&cap[1], &cap[2]);
            if !ident.is_match(value) {
                found.push(format!("{file}: {name}=\"{value}\""));
            }
        }
    }
    assert!(
        found.is_empty(),
        "Alpine attributes must be plain identifiers:\n{}",
        found.join("\n")
    );
}

#[test]
fn only_views_rs_talks_to_tera() {
    assert_absent(
        &["web"],
        &["tera::", ".render("],
        &["web/src/views.rs"],
        "render through views::render_page so every page gets the shared context and headers",
    );
}

// ── Authorization ────────────────────────────────────────────────────────────

#[test]
fn access_is_never_decided_by_comparing_roles() {
    // Roles only pick default grants; a check like `role == Admin` would let a
    // revoked permission keep working.
    assert_absent(
        &["application", "web"],
        &[
            "== UserRole::",
            "!= UserRole::",
            "matches!(user.role",
            "role_code == \"admin\"",
            "RequireAdmin",
            "RequireProviderOrAdmin",
        ],
        &[],
        "decide access with actor.require(PERM_...) inside the use case",
    );
}

#[test]
fn every_use_case_taking_an_actor_checks_a_permission_first() {
    // Reading your own data needs a session but no permission key.
    const SESSION_ONLY: &[&str] = &[
        "get_profile",
        "list_products",
        "get_product",
        "list_services",
        "get_service",
        "count_own_calls",
        "own_business_id",
        "list_own_reviews",
        "count_own_reviews",
    ];
    let sig = regex::Regex::new(r"pub async fn (\w+)\(\s*&self,\s*actor: &Actor").unwrap();
    let mut missing = Vec::new();
    for (file, src) in sources("application") {
        if !file.contains("/usecases/") {
            continue;
        }
        for m in sig.captures_iter(&src) {
            let name = m.get(1).unwrap().as_str();
            let after = &src[m.get(0).unwrap().end()..];
            // The body starts at the first `{` after the (possibly wrapped) signature.
            let body = after.split_once('{').map(|(_, b)| b).unwrap_or_default();
            let body_start: String = body.lines().take(3).collect::<Vec<_>>().join("\n");
            if !body_start.contains("actor.require(") && !SESSION_ONLY.contains(&name) {
                missing.push(format!("{file}: {name}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "use cases that take an Actor but never require a permission:\n{}",
        missing.join("\n")
    );
}

// ── User-facing text ─────────────────────────────────────────────────────────

/// The code a production build runs: everything before `#[cfg(test)]`,
/// `//` comment lines blanked so line numbers still match.
fn shipped(src: &str) -> String {
    src.lines()
        .take_while(|l| l.trim() != "#[cfg(test)]")
        .map(|l| {
            if l.trim_start().starts_with("//") {
                ""
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A template with its `{# … #}` comments blanked, line numbers kept.
fn without_tera_comments(src: &str) -> String {
    regex::Regex::new(r"(?s)\{#.*?#\}")
        .unwrap()
        .replace_all(src, |c: &regex::Captures| {
            c[0].chars().filter(|ch| *ch == '\n').collect::<String>()
        })
        .into_owned()
}

#[test]
fn every_text_key_used_has_text() {
    let locale = web::locale::Locale::vi().unwrap();
    let sections: std::collections::BTreeSet<&str> = locale
        .text_keys()
        .filter_map(|k| k.split('.').next())
        .collect();
    let mut missing = Vec::new();

    let in_template = regex::Regex::new(r#"\bt\(key="([^"]+)""#).unwrap();
    for (file, src) in templates() {
        for (i, line) in src.lines().enumerate() {
            for m in in_template.captures_iter(line) {
                if locale.lookup(&m[1]).is_none() {
                    missing.push(format!("templates/{file}:{}: {}", i + 1, &m[1]));
                }
            }
        }
    }

    // Rust passes keys around as plain literals (menu tables, sort labels);
    // any literal shaped `section.name` with a known section must exist.
    let in_rust = regex::Regex::new(r#""([a-z_]+)\.([a-z0-9_.]+)""#).unwrap();
    for (file, src) in sources("web") {
        for (i, line) in shipped(&src).lines().enumerate() {
            for m in in_rust.captures_iter(line) {
                let key = format!("{}.{}", &m[1], &m[2]);
                if sections.contains(&m[1]) && locale.lookup(&key).is_none() {
                    missing.push(format!("{file}:{}: {key}", i + 1));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "keys with no text in web/locales/vi.toml:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_icon_list_is_the_vendored_fonts() {
    // Every name the vendored stylesheet draws (`.fa-…:before`): the picker
    // offers each, and a name it lacks would draw nothing. After a Font
    // Awesome update, regenerate `application/src/icons/names.rs`.
    let css = fs::read_to_string(
        crates_dir().join("web/static/vendor/fontawesome-6.5.1/css/fontawesome.min.css"),
    )
    .unwrap();
    let drawn: std::collections::BTreeSet<&str> =
        regex::Regex::new(r"\.(fa-[a-z0-9-]+):before[,{]")
            .unwrap()
            .captures_iter(&css)
            .map(|c| c.get(1).unwrap().as_str())
            .collect();
    let listed: std::collections::BTreeSet<&str> =
        application::icons::ICONS.iter().copied().collect();
    let missing: Vec<&str> = drawn.difference(&listed).copied().collect();
    let extra: Vec<&str> = listed.difference(&drawn).copied().collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "application/src/icons/names.rs differs from the vendored Font Awesome:\n\
         missing: {}\nnot drawn: {}",
        missing.join(", "),
        extra.join(", ")
    );
}

#[test]
fn user_facing_text_lives_in_the_locale_files() {
    // Vietnamese letters: any of them in code or markup is text that a
    // second language could not replace.
    let vietnamese = regex::Regex::new(
        "[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ\
         ÀÁẠẢÃÂẦẤẬẨẪĂẰẮẶẲẴÈÉẸẺẼÊỀẾỆỂỄÌÍỊỈĨÒÓỌỎÕÔỒỐỘỔỖƠỜỚỢỞỠÙÚỤỦŨƯỪỨỰỬỮỲÝỴỶỸĐ]",
    )
    .unwrap();
    // Category and location seeds (rows an admin edits afterwards, so they are
    // data, not wording), the slug rule that folds `đ` to `d`, and the search
    // synonyms (words matched against, never shown).
    const ALLOWED: &[&str] = &[
        "application/src/catalogue.rs",
        "application/src/slug.rs",
        "domain/src/search_terms.rs",
    ];
    let mut found = Vec::new();
    for name in ["domain", "application", "infrastructure", "web"] {
        for (file, src) in sources(name) {
            if ALLOWED.contains(&file.as_str()) {
                continue;
            }
            for (i, line) in shipped(&src).lines().enumerate() {
                if vietnamese.is_match(line) {
                    found.push(format!("{file}:{}: {}", i + 1, line.trim()));
                }
            }
        }
    }
    for (file, src) in templates() {
        for (i, line) in without_tera_comments(&src).lines().enumerate() {
            if vietnamese.is_match(line) {
                found.push(format!("templates/{file}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    let app_js = crates_dir().join("web/static/js/app.js");
    for (i, line) in fs::read_to_string(app_js).unwrap().lines().enumerate() {
        if !line.trim_start().starts_with("//") && vietnamese.is_match(line) {
            found.push(format!("web/static/js/app.js:{}: {}", i + 1, line.trim()));
        }
    }
    assert!(
        found.is_empty(),
        "user-facing text belongs in web/locales/vi.toml ([text], read with t() or \
         Locale::text), not in code:\n{}",
        found.join("\n")
    );
}

// ── Test layout ──────────────────────────────────────────────────────────────

#[test]
fn integration_tests_are_one_binary() {
    // A file directly under tests/ is a binary of its own that links the whole
    // workspace again; a file in tests/it/ that main.rs does not declare
    // never runs.
    let tests = crates_dir().join("tests").join("tests");
    let loose: Vec<String> = fs::read_dir(&tests)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(
        loose.is_empty(),
        "move these into tests/it/ and declare them in tests/it/main.rs: {loose:?}"
    );

    let it = tests.join("it");
    let main = fs::read_to_string(it.join("main.rs")).unwrap();
    let undeclared: Vec<String> = fs::read_dir(&it)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            let is_module = path.extension().is_some_and(|e| e == "rs") && stem != "main";
            (is_module && !main.contains(&format!("mod {stem};"))).then_some(stem)
        })
        .collect();
    assert!(
        undeclared.is_empty(),
        "declare these in tests/it/main.rs: {undeclared:?}"
    );
}

/// One toolbar for every admin list: the order lives on the result bar, the
/// status chips inside the toolbar, never beside it as before.
#[test]
fn admin_lists_share_one_toolbar() {
    let mut broken = Vec::new();
    for (file, src) in templates() {
        if !file.contains("pages/admin/") {
            continue;
        }
        if src.contains("status_chips") {
            broken.push(format!(
                "{file}: status chips go through admin_search(chips=)"
            ));
        }
        if src.contains("admin_results(") && !src.contains("admin_search(") {
            broken.push(format!("{file}: a result bar without the toolbar"));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

// ── Workflows ────────────────────────────────────────────────────────────────

/// The `if:` expression of `job` in a workflow file, whitespace removed and
/// `${{ }}` unwrapped; continuation lines (a folded `>-` block) are joined.
fn job_condition(workflow: &str, job: &str) -> String {
    let src = fs::read_to_string(crates_dir().join("../..").join(workflow)).unwrap();
    let lines: Vec<&str> = src.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let start = lines
        .iter()
        .position(|l| l.trim_end() == format!("  {job}:"))
        .unwrap_or_else(|| panic!("{workflow} has no job `{job}`"));
    let mut expr = String::new();
    let mut in_if = None;
    for line in &lines[start + 1..] {
        if !line.trim().is_empty() && indent(line) <= 2 {
            break;
        }
        match in_if {
            None => {
                if let Some(rest) = line.trim_start().strip_prefix("if:") {
                    in_if = Some(indent(line));
                    expr.push_str(rest);
                }
            }
            Some(at) if !line.trim().is_empty() && indent(line) > at => expr.push_str(line),
            Some(_) => break,
        }
    }
    assert!(in_if.is_some(), "{workflow}: job `{job}` has no `if:`");
    let expr: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let expr = expr.trim_start_matches(">-").trim_start_matches('>');
    let expr = expr
        .strip_prefix("${{")
        .and_then(|e| e.strip_suffix("}}"))
        .unwrap_or(expr);
    expr.to_string()
}

/// `expr` split on `op` outside parentheses, each part's enclosing parentheses removed.
fn split_top(expr: &str, op: &str) -> Vec<String> {
    fn unwrap(mut s: &str) -> &str {
        while s.starts_with('(') && s.ends_with(')') {
            let inner = &s[1..s.len() - 1];
            let mut depth = 0i32;
            let balanced = inner.chars().all(|c| {
                depth += match c {
                    '(' => 1,
                    ')' => -1,
                    _ => 0,
                };
                depth >= 0
            });
            if !balanced || depth != 0 {
                break;
            }
            s = inner;
        }
        s
    }
    let mut parts = Vec::new();
    let (mut depth, mut from, bytes) = (0i32, 0, expr.as_bytes());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth == 0 && expr[i..].starts_with(op) => {
                parts.push(unwrap(&expr[from..i]).to_string());
                i += op.len();
                from = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(unwrap(&expr[from..]).to_string());
    parts
}

/// Deploy builds the checked-out commit and runs its `deploy/` scripts on the
/// VM, so it may run only by hand or after CI passed on a push in this
/// repository: never for a pull request's CI run, nor a fork's (a fork picks
/// its branch name, so the `branches:` filter alone lets it through).
#[test]
fn tc_1_deploy_runs_only_for_a_push_in_this_repository() {
    let expr = job_condition(".github/workflows/deploy.yml", "deploy");
    let has = |conjuncts: &[String], a: &str, b: &str| {
        conjuncts
            .iter()
            .any(|c| *c == format!("{a}=={b}") || *c == format!("{b}=={a}"))
    };
    let mut broken = Vec::new();
    for branch in split_top(&expr, "||") {
        let conjuncts = split_top(&branch, "&&");
        if has(&conjuncts, "github.event_name", "'workflow_dispatch'") {
            continue;
        }
        let missing: Vec<&str> = [
            ("github.event.workflow_run.conclusion", "'success'"),
            ("github.event.workflow_run.event", "'push'"),
            (
                "github.event.workflow_run.head_repository.full_name",
                "github.repository",
            ),
        ]
        .iter()
        .filter(|(a, b)| !has(&conjuncts, a, b))
        .map(|(a, _)| *a)
        .collect();
        if !missing.is_empty() {
            broken.push(format!("`{branch}` does not check {missing:?}"));
        }
    }
    assert!(
        broken.is_empty(),
        "deploy.yml's deploy job can run for a workflow_run that is not a passed push \
         in this repository (condition: `{expr}`):\n{}",
        broken.join("\n")
    );
}

/// B-2: `backend/deny.toml` (bans, licenses, sources) is enforced by CI, on
/// every change and weekly like cargo audit, not only by hand. The tool is
/// pinned: the cargo-deny action by a commit SHA, or cargo-deny by version.
/// Advisories stay with cargo audit (chrono's advisory is open by decision).
#[test]
fn tc_2_ci_runs_cargo_deny_on_bans_licenses_and_sources() {
    const WORKFLOW: &str = ".github/workflows/audit.yml";
    let src = fs::read_to_string(crates_dir().join("../..").join(WORKFLOW)).unwrap();
    let lines: Vec<&str> = src
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let checks_all = |words: &str| {
        let words: Vec<&str> = words.split_whitespace().collect();
        ["check", "bans", "licenses", "sources"]
            .iter()
            .all(|w| words.contains(w))
    };
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let text = line.trim_start().trim_start_matches("- ");
        // A run step: `cargo deny … check bans licenses sources`, cargo-deny
        // installed at a pinned version.
        if let Some(at) = text.find("cargo deny") {
            if checks_all(&text[at..]) {
                let pinned = lines.iter().any(|l| {
                    l.contains("cargo-deny")
                        && (l.contains("--version") || l.contains("cargo-deny@"))
                });
                found.push((text.trim().to_string(), pinned));
            }
        }
        // The action, with `command:` / `arguments:` in its `with:` block.
        if let Some(reference) = text
            .strip_prefix("uses:")
            .map(str::trim)
            .and_then(|u| u.strip_prefix("EmbarkStudios/cargo-deny-action@"))
        {
            let reference = reference.split_whitespace().next().unwrap_or("");
            let mut words = String::new();
            for l in &lines[i + 1..] {
                if !l.trim().is_empty() && indent(l) <= indent(line) {
                    break;
                }
                for key in ["command:", "arguments:"] {
                    if let Some(v) = l.trim().strip_prefix(key) {
                        words.push(' ');
                        words.push_str(v);
                    }
                }
            }
            if checks_all(&words) {
                let pinned =
                    reference.len() == 40 && reference.chars().all(|c| c.is_ascii_hexdigit());
                found.push((format!("cargo-deny-action@{reference}"), pinned));
            }
        }
    }
    assert!(
        !found.is_empty(),
        "{WORKFLOW} has no step running `cargo deny check bans licenses sources` \
         (a run step, or EmbarkStudios/cargo-deny-action with that command)"
    );
    let unpinned: Vec<&String> = found.iter().filter(|(_, p)| !p).map(|(s, _)| s).collect();
    assert!(
        unpinned.is_empty(),
        "{WORKFLOW}: cargo deny is not pinned (the action by a commit SHA, or cargo-deny \
         installed with --version): {unpinned:?}"
    );
}

// ── Logs ─────────────────────────────────────────────────────────────────────

/// Each tracing macro call (`info!(`, `warn!(`, …) in `src` outside `//`
/// comments: its first line (1-based) and its arguments up to the matching
/// parenthesis.
fn log_calls(src: &str) -> Vec<(usize, String)> {
    let call = regex::Regex::new(r"\b(trace|debug|info|warn|error)!\(").unwrap();
    let mut calls = Vec::new();
    for m in call.find_iter(src) {
        let before = &src[..m.start()];
        let line_start = before.rsplit('\n').next().unwrap_or("");
        if line_start.trim_start().starts_with("//") {
            continue;
        }
        let line = before.matches('\n').count() + 1;
        let mut depth = 1;
        let mut end = src.len();
        for (i, c) in src[m.end()..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = m.end() + i;
                break;
            }
        }
        calls.push((line, src[m.end()..end].to_string()));
    }
    calls
}

/// B-4: a recipient's address is personal data; the email adapters' log lines
/// carry it masked (`mask_email`) or not at all, never in full. The address is
/// the adapters' `to_email` (and `send`'s `to`).
#[test]
fn tc_4_email_logs_never_hold_a_recipient_address() {
    const FILE: &str = "infrastructure/src/email_service.rs";
    let src = fs::read_to_string(crates_dir().join(FILE)).unwrap();
    let masked = regex::Regex::new(r"mask_email\([^()]*\)").unwrap();
    let address = regex::Regex::new(r"\b(to_email|to)\b").unwrap();
    let inline = regex::Regex::new(r"\{(to_email|to)[}:]").unwrap();
    let literal = regex::Regex::new(r#""(\\.|[^"\\])*""#).unwrap();
    let mut found = Vec::new();
    for (line, args) in log_calls(&src) {
        let args = masked.replace_all(&args, "");
        // Field values (`to = to_email`, `%to`) and shorthand fields
        // (`to_email`), string literals left out; a field's own name
        // (`to = …`) is not the address.
        let code = literal.replace_all(&args, "\"\"");
        let leaks_field = code.split(',').any(|arg| {
            let value = arg.split_once('=').map_or(arg, |(_, v)| v);
            address.is_match(value)
        });
        // A message string capturing it (`"sent to {to_email}"`).
        let leaks_text = inline.is_match(&args);
        if leaks_field || leaks_text {
            let shown = args.split_whitespace().collect::<Vec<_>>().join(" ");
            found.push(format!("{FILE}:{line} logs the address: ({shown})"));
        }
    }
    assert!(
        found.is_empty(),
        "log the recipient masked (mask_email) or not at all:\n{}",
        found.join("\n")
    );
}

// ── Dependencies and capabilities ────────────────────────────────────────────

/// B-5 (guard): the server never starts another program; nothing in it needs
/// to, and a spawned process is a path from input to a shell.
#[test]
fn tc_5_production_crates_never_spawn_a_process() {
    assert_absent(
        &[
            "domain",
            "application",
            "infrastructure",
            "web",
            "../migration",
        ],
        &[
            // The spawning API only: `std::process::ExitCode` (main) and
            // `std::process::id()` (a test's temporary folder) start nothing.
            "process::Command",
            "tokio::process",
            "process::Child",
            "process::Stdio",
        ],
        &[],
        "the server must not spawn processes",
    );
}

/// B-5 (guard): XML parsers are an attack surface (entities, depth); the only
/// one allowed is quick-xml under object_store (the R2 / Cloud Storage answers).
#[test]
fn tc_6_only_object_store_pulls_in_an_xml_parser() {
    const PARSERS: [&str; 3] = ["quick-xml", "xml-rs", "roxmltree"];
    const ALLOWED: &str = "object_store";
    let lock = fs::read_to_string(crates_dir().join("../Cargo.lock")).unwrap();
    let mut found = Vec::new();
    let mut packages = 0;
    for package in lock.split("[[package]]").skip(1) {
        let mut name = "";
        let mut in_deps = false;
        let mut deps = Vec::new();
        for line in package.lines().map(str::trim) {
            if let Some(n) = line.strip_prefix("name = ") {
                name = n.trim_matches('"');
            } else if line.starts_with("dependencies = [") {
                in_deps = !line.ends_with(']');
            } else if in_deps {
                if line == "]" {
                    in_deps = false;
                } else {
                    // `"quick-xml",` or `"quick-xml 0.38.0",`
                    let dep = line.trim_matches(|c| c == '"' || c == ',');
                    deps.push(dep.split(' ').next().unwrap_or(dep).to_string());
                }
            }
        }
        assert!(!name.is_empty(), "a Cargo.lock package without a name");
        packages += 1;
        for dep in deps {
            if PARSERS.contains(&dep.as_str()) && name != ALLOWED {
                found.push(format!("{name} depends on {dep}"));
            }
        }
    }
    assert!(packages > 100, "Cargo.lock read as {packages} packages");
    assert!(
        found.is_empty(),
        "an XML parser is pulled in outside {ALLOWED}:\n{}",
        found.join("\n")
    );
}

// ── Leftovers ────────────────────────────────────────────────────────────────

/// (path relative to `crates/`, contents) for every file under `dir` (relative
/// to `crates/`) whose extension is one of `exts`.
fn files_under(dir: &str, exts: &[&str]) -> Vec<(String, String)> {
    fn walk(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, exts, out);
            } else if path
                .extension()
                .is_some_and(|e| exts.iter().any(|x| e == *x))
            {
                out.push(path);
            }
        }
    }
    let root = crates_dir();
    let mut files = Vec::new();
    walk(&root.join(dir), exts, &mut files);
    assert!(!files.is_empty(), "no {exts:?} files found under {dir}");
    files
        .into_iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            (rel, fs::read_to_string(&p).unwrap())
        })
        .collect()
}

/// The code that reads text and draws markup: `web`'s shipped Rust, its
/// templates (Tera comments out), the islands' sources.
fn page_code() -> Vec<(String, String)> {
    let mut code: Vec<(String, String)> = sources("web")
        .into_iter()
        .map(|(f, s)| (f, shipped(&s)))
        .collect();
    code.extend(
        templates()
            .into_iter()
            .map(|(f, s)| (format!("web/templates/{f}"), without_tera_comments(&s))),
    );
    code.extend(files_under("../islands/src", &["js", "ts", "svelte"]));
    code
}

/// F-5 (guard): every `[text]` key of the locale files is read by the code.
/// A key is read when it appears as a literal (`"section.name"`) in `web`'s
/// shipped Rust, a template or an island, or when it belongs to a family the
/// code builds at run time: `format!("role.{code}")` in Rust, `"role." ~ x`
/// in a template. The families are taken from those expressions, so a new one
/// needs no list here.
#[test]
fn tc_7_every_text_key_is_used() {
    let vi = web::locale::Locale::vi().unwrap();
    let en = web::locale::Locale::en().unwrap();
    let keys: std::collections::BTreeSet<&str> = vi.text_keys().chain(en.text_keys()).collect();
    assert!(
        keys.len() > 100,
        "the locale files read as {} keys",
        keys.len()
    );

    let code = page_code();
    let built = [
        // Rust: `format!("role.{code}")`, `format!("settings.key.{}_hint", k)`
        regex::Regex::new(r#"format!\(\s*"([a-z0-9_]+\.[a-z0-9_.]*)\{"#).unwrap(),
        // Tera: `t(key="role." ~ code)`
        regex::Regex::new(r#"["']([a-z0-9_]+\.[a-z0-9_.]*)["']\s*~"#).unwrap(),
    ];
    let families: std::collections::BTreeSet<String> = code
        .iter()
        .flat_map(|(_, src)| {
            built
                .iter()
                .flat_map(|re| re.captures_iter(src).map(|c| c[1].to_string()))
                .collect::<Vec<_>>()
        })
        .collect();

    let unused: Vec<&str> = keys
        .into_iter()
        .filter(|k| {
            let quoted = [format!("\"{k}\""), format!("'{k}'")];
            !code
                .iter()
                .any(|(_, src)| quoted.iter().any(|q| src.contains(q.as_str())))
                && !families.iter().any(|f| k.starts_with(f.as_str()))
        })
        .collect();
    assert!(
        unused.is_empty(),
        "[text] keys in web/locales/vi.toml or en.toml that no code reads (no literal \
         in web/src, templates or islands/src, and no family built at run time: {}); \
         remove them from both files:\n{}",
        families.into_iter().collect::<Vec<_>>().join(" "),
        unused.join("\n")
    );
}

/// Every class a CSS file's selectors name, once, with the 1-based line of the
/// first selector naming it and that selector. Comments, quoted strings and
/// at-rule preludes (`@media …`) are skipped; declarations are never read.
fn css_classes(css: &str) -> Vec<(String, usize, String)> {
    let blank = |re: &str, s: &str| {
        regex::Regex::new(re)
            .unwrap()
            .replace_all(s, |c: &regex::Captures| {
                c[0].chars()
                    .map(|ch| if ch == '\n' { '\n' } else { ' ' })
                    .collect::<String>()
            })
            .into_owned()
    };
    let css = blank(r"(?s)/\*.*?\*/", css);
    let css = blank(r#""[^"\n]*"|'[^'\n]*'"#, &css);
    let prelude = regex::Regex::new(r"[^{}]*\{").unwrap();
    let class = regex::Regex::new(r"\.(-?[A-Za-z_][A-Za-z0-9_-]*)").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for m in prelude.find_iter(&css) {
        let text = m.as_str().trim_end_matches('{');
        if text.trim_start().starts_with('@') {
            continue;
        }
        let leading = text.len() - text.trim_start().len();
        let line = css[..m.start() + leading].matches('\n').count() + 1;
        let selector = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for c in class.captures_iter(text) {
            if seen.insert(c[1].to_string()) {
                out.push((c[1].to_string(), line, selector.clone()));
            }
        }
    }
    out
}

/// F-6 (guard): every class `static/css/app.css` styles is drawn by a
/// template, `web`'s shipped Rust, an island or a script (ours, or a vendored
/// one, which adds its own classes at run time). A class whose name is built
/// from a variable is used when its prefix is: `class="badge--{{ tone }}"`,
/// `"text-" ~ tone`, `format!("chip--{tone}")`, `pin-${kind}` in a JS
/// template string; those prefixes are taken from the code. The one
/// allow-list is Bootstrap's spacing utilities, re-scaled as a whole to the
/// 17 px root on purpose.
#[test]
fn tc_8_every_css_class_is_used() {
    // `.mt-3`, `.my-0`, `.ps-2`, `.p-4`, `.gap-1`, `.column-gap-2`, `.g-3`:
    // the re-scale pins every step of the scale, used today or not.
    let spacing_rescale =
        regex::Regex::new(r"^(?:[mp][tbsexy]?|gap|column-gap|row-gap|g[xy]?)-[0-5]$").unwrap();

    let css = fs::read_to_string(crates_dir().join("web/static/css/app.css")).unwrap();
    let classes = css_classes(&css);
    assert!(
        classes.len() > 100,
        "app.css read as {} classes",
        classes.len()
    );

    let mut code = page_code();
    code.extend(files_under("web/static/js", &["js"]));
    code.extend(files_under("web/static/vendor", &["js"]));
    let token = regex::Regex::new(r"[A-Za-z0-9_-]+").unwrap();
    let tokens: std::collections::BTreeSet<&str> = code
        .iter()
        .flat_map(|(_, src)| token.find_iter(src).map(|m| m.as_str()))
        .collect();
    let built = [
        // Tera: `"text-" ~ tone`
        regex::Regex::new(r#"["']([A-Za-z][A-Za-z0-9_-]*[-_])["']\s*~"#).unwrap(),
        // Rust: `format!("chip--{tone}")`; JS: `pin-${kind}`, `"pin-" + kind`
        regex::Regex::new(r"([A-Za-z][A-Za-z0-9_-]*-)\{[^{]").unwrap(),
        regex::Regex::new(r"([A-Za-z][A-Za-z0-9_-]*[-_])\$\{").unwrap(),
        regex::Regex::new(r#"["']([A-Za-z][A-Za-z0-9_-]*-)["']\s*\+"#).unwrap(),
    ];
    let mut prefixes: std::collections::BTreeSet<&str> = code
        .iter()
        .flat_map(|(_, src)| {
            built
                .iter()
                .flat_map(|re| {
                    re.captures_iter(src)
                        .map(|c| c.get(1).unwrap().as_str())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    // Tera: `class="badge badge--{{ tone }}"`. Only inside a class attribute:
    // `id="info-{{ code }}"` builds no class.
    let in_markup = regex::Regex::new(r"([A-Za-z][A-Za-z0-9_-]*[-_])\{\{").unwrap();
    let attribute = regex::Regex::new(r#"([A-Za-z][A-Za-z0-9_:-]*)="[^"]*$"#).unwrap();
    for (file, src) in &code {
        if !file.starts_with("web/templates/") {
            continue;
        }
        for line in src.lines() {
            for c in in_markup.captures_iter(line) {
                let before = &line[..c.get(0).unwrap().start()];
                if attribute.captures(before).is_some_and(|a| &a[1] == "class") {
                    prefixes.insert(c.get(1).unwrap().as_str());
                }
            }
        }
    }

    let unused: Vec<String> = classes
        .into_iter()
        .filter(|(name, _, _)| {
            !tokens.contains(name.as_str())
                && !prefixes.iter().any(|p| name.starts_with(p))
                && !spacing_rescale.is_match(name)
        })
        .map(|(name, line, selector)| format!("app.css:{line}: .{name}  (in `{selector}`)"))
        .collect();
    assert!(
        unused.is_empty(),
        "classes web/static/css/app.css styles that no template, code or script draws; \
         remove their rules (or the dead selector from a list):\n{}",
        unused.join("\n")
    );
}

// ── Shared helpers and wiring (code audit 2026-12-01, B6 and B7) ─────────────

/// `src` with its comments blanked and, unless `keep_strings`, the insides of
/// its string and char literals too. Every byte stays in place (a multi-byte
/// letter becomes as many spaces, newlines are kept), so offsets and line
/// numbers still match the file.
fn blank_comments(src: &str, keep_strings: bool) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut out[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let end = src[i..].find('\n').map_or(b.len(), |n| i + n);
                blank(&mut out, i, end);
                i = end;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let (mut depth, mut j) = (1, i + 2);
                while j < b.len() && depth > 0 {
                    if b[j..].starts_with(b"/*") {
                        depth += 1;
                        j += 2;
                    } else if b[j..].starts_with(b"*/") {
                        depth -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                blank(&mut out, i, j);
                i = j;
            }
            // Raw strings: r"…", r#"…"#, br"…".
            b'r' if (i == 0
                || !is_ident(b[i - 1])
                || (b[i - 1] == b'b' && (i < 2 || !is_ident(b[i - 2]))))
                && matches!(b.get(i + 1), Some(b'"') | Some(b'#')) =>
            {
                let hashes = b[i + 1..].iter().take_while(|c| **c == b'#').count();
                if b.get(i + 1 + hashes) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let open = i + 2 + hashes;
                let close = format!("\"{}", "#".repeat(hashes));
                let end = src[open..].find(&close).map_or(b.len(), |n| open + n);
                if !keep_strings {
                    blank(&mut out, open, end);
                }
                i = (end + close.len()).min(b.len());
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let j = j.min(b.len());
                if !keep_strings {
                    blank(&mut out, i + 1, j);
                }
                i = j + 1;
            }
            // A char literal ('x', '\n', '{'); a lifetime ('a) is left alone.
            b'\'' => {
                let rest = &src[i + 1..];
                let end = if rest.starts_with('\\') {
                    rest[2..].find('\'').map(|n| i + 3 + n)
                } else {
                    rest.chars()
                        .next()
                        .filter(|c| rest[c.len_utf8()..].starts_with('\''))
                        .map(|c| i + 1 + c.len_utf8())
                };
                match end {
                    Some(end) => {
                        if !keep_strings {
                            blank(&mut out, i + 1, end);
                        }
                        i = end + 1;
                    }
                    None => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    // A blanked multi-byte letter becomes ASCII spaces; one kept stays whole.
    String::from_utf8(out).expect("blanking keeps UTF-8 valid")
}

/// Byte ranges of the items under `#[cfg(test)]` in `code` (comments and
/// strings already blanked): from the attribute to the end of the item, its
/// closing brace or its `;`.
fn test_items(code: &str) -> Vec<(usize, usize)> {
    const ATTR: &str = "#[cfg(test)]";
    let b = code.as_bytes();
    let mut ranges = Vec::new();
    for (at, _) in code.match_indices(ATTR) {
        let mut depth = 0i32;
        let mut j = at + ATTR.len();
        let mut end = b.len();
        while j < b.len() {
            match b[j] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b';' if depth == 0 => {
                    end = j + 1;
                    break;
                }
                b'{' if depth == 0 => {
                    let mut braces = 0i32;
                    while j < b.len() {
                        match b[j] {
                            b'{' => braces += 1,
                            b'}' => braces -= 1,
                            _ => {}
                        }
                        j += 1;
                        if braces == 0 {
                            break;
                        }
                    }
                    end = j;
                    break;
                }
                _ => {}
            }
            j += 1;
        }
        ranges.push((at, end));
    }
    ranges
}

/// The code a production build compiles: comments and every `#[cfg(test)]`
/// item blanked, wherever it sits in the file (unlike `shipped`, which stops
/// at the first one); string literals kept when `keep_strings`. Line numbers
/// still match the file.
fn production_code(src: &str, keep_strings: bool) -> String {
    let mut out = blank_comments(src, keep_strings).into_bytes();
    for (from, to) in test_items(&blank_comments(src, false)) {
        for c in &mut out[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    }
    String::from_utf8(out).expect("blanking keeps UTF-8 valid")
}

/// The 1-based line of byte `at` in `src`.
fn line_of(src: &str, at: usize) -> usize {
    src[..at].matches('\n').count() + 1
}

/// `web`'s production code (`production_code`), file by file, for the files
/// under `web/src/<under>`.
fn web_code_under(under: &str, keep_strings: bool) -> Vec<(String, String)> {
    let prefix = format!("web/src/{under}");
    sources("web")
        .into_iter()
        .filter(|(f, _)| f.starts_with(&prefix))
        .map(|(f, s)| {
            let code = production_code(&s, keep_strings);
            (f, code)
        })
        .collect()
}

/// `file:line: the line` (as the file has it) for every match of `re` in
/// `files`' code.
fn matches_in(files: &[(String, String)], re: &regex::Regex) -> Vec<String> {
    files
        .iter()
        .flat_map(|(file, code)| {
            re.find_iter(code).map(move |m| {
                let line = line_of(code, m.start());
                format!("{file}:{line}: {}", source_line(file, line))
            })
        })
        .collect()
}

/// Line `line` (1-based) of `file` (relative to `crates/`), trimmed.
fn source_line(file: &str, line: usize) -> String {
    fs::read_to_string(crates_dir().join(file))
        .unwrap()
        .lines()
        .nth(line - 1)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// F-8 (guard): a route name becomes a URL through `routes::url`, its
/// `UrlError` turned into a `domain::Error` by one conversion. No page module
/// wraps it in a `fn url(` of its own, and no code in `web` maps the error by
/// hand (`url(…).map_err(…)`): `?` does it.
#[test]
fn tc_9_route_urls_have_one_error_conversion() {
    let wrapper = regex::Regex::new(r"\bfn\s+url\s*\(").unwrap();
    let mut found: Vec<String> = matches_in(&web_code_under("pages/", false), &wrapper)
        .into_iter()
        .map(|m| format!("{m}  (a page's own url wrapper)"))
        .collect();

    let call = regex::Regex::new(r"\burl\s*\(").unwrap();
    for (file, code) in web_code_under("", false) {
        if file == "web/src/routes.rs" {
            continue;
        }
        for m in call.find_iter(&code) {
            if code[..m.start()].trim_end().ends_with("fn") {
                continue;
            }
            // The call's closing parenthesis.
            let mut depth = 0i32;
            let mut end = code.len();
            for (i, c) in code[m.end() - 1..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    end = m.end() + i;
                    break;
                }
            }
            if code[end..].trim_start().starts_with(".map_err(") {
                let line = line_of(&code, m.start());
                found.push(format!(
                    "{file}:{line}: {}  (UrlError mapped by hand)",
                    source_line(&file, line)
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} places turn routes::url's UrlError into an Error themselves; convert it once \
         (e.g. From<UrlError> for Error) and call routes::url(…)? directly:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// F-8 (guard): owned query pairs are borrowed for `with_query` and friends by
/// one shared helper; the closure `|(k, v)| (*k, v.as_str())` is written once.
#[test]
fn tc_10_query_pairs_are_borrowed_by_one_helper() {
    let closure = regex::Regex::new(
        r"\|\s*\(\s*(\w+)\s*,\s*(\w+)\s*\)\s*\|\s*\(\s*\*\s*(\w+)\s*,\s*(\w+)\s*\.as_str\(\)\s*\)",
    )
    .unwrap();
    let mut found = Vec::new();
    for (file, code) in web_code_under("", false) {
        for c in closure.captures_iter(&code) {
            if c[1] == c[3] && c[2] == c[4] {
                let line = line_of(&code, c.get(0).unwrap().start());
                found.push(format!("{file}:{line}: {}", source_line(&file, line)));
            }
        }
    }
    assert!(
        found.len() <= 1,
        "`|(k, v)| (*k, v.as_str())` is written {} times; keep it in the one shared \
         `borrowed` helper and call that:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// F-8 (guard): who is looking (signed in, or an anonymous visitor told apart
/// by their address) is decided in one place in `web`: each `Visitor` variant
/// is built once, both in the same file.
#[test]
fn tc_11_one_visitor_builder() {
    let built = [
        regex::Regex::new(r"\bVisitor::SignedIn\b").unwrap(),
        regex::Regex::new(r"\bVisitor::Anonymous\s*\{").unwrap(),
    ];
    let code = web_code_under("", false);
    let found: Vec<String> = built.iter().flat_map(|re| matches_in(&code, re)).collect();
    let files: std::collections::BTreeSet<&str> = found
        .iter()
        .map(|m| m.split(':').next().unwrap_or(""))
        .collect();
    assert!(
        found.len() <= built.len() && files.len() <= 1,
        "Visitor is built in {} places across {} files; build it in one shared function:\n{}",
        found.len(),
        files.len(),
        found.join("\n")
    );
}

/// F-9 (guard): the result tabs of `/search` and `/explore` (`services`,
/// `products`, `providers`, `all`) have one definition: their codes and
/// labels live in one tab type. A definition is a `&str` constant holding a
/// code, a match arm returning one, or a code paired with a text key in a
/// tuple; they may sit in one file only, and no `TAB_…` constant is left. The
/// views of `/services` and `/providers` (`services::VIEW_SERVICES`,
/// `VIEW_PROVIDERS`) are another pair of tabs, left out by name.
#[test]
fn tc_12_result_tabs_have_one_definition() {
    const CODES: &str = "services|products|providers|all";
    const OTHER_TABS: &[&str] = &["VIEW_SERVICES", "VIEW_PROVIDERS"];
    let definitions = [
        regex::Regex::new(&format!(
            r#"\bconst\s+(\w+)\s*:\s*&(?:'static\s+)?str\s*=\s*"(?:{CODES})""#
        ))
        .unwrap(),
        regex::Regex::new(&format!(r#"=>\s*"(?:{CODES})""#)).unwrap(),
        regex::Regex::new(&format!(r#"\(\s*"(?:{CODES})"\s*,\s*"[a-z_]+\.[a-z_.]+""#)).unwrap(),
    ];
    let mut found: Vec<(String, String)> = Vec::new();
    for (file, code) in web_code_under("", true) {
        for re in &definitions {
            for c in re.captures_iter(&code) {
                if c.get(1).is_some_and(|n| OTHER_TABS.contains(&n.as_str())) {
                    continue;
                }
                let line = line_of(&code, c.get(0).unwrap().start());
                found.push((
                    file.clone(),
                    format!("{file}:{line}: {}", source_line(&file, line)),
                ));
            }
        }
    }
    let files: std::collections::BTreeSet<&str> = found.iter().map(|(f, _)| f.as_str()).collect();
    let tab_consts = found.iter().filter(|(_, l)| l.contains("TAB_")).count();
    assert!(
        files.len() <= 1 && tab_consts == 0,
        "the result tab codes are defined in {} files ({}), {tab_consts} of them as TAB_ \
         constants; define them once, in the tab type /search and /explore share, with \
         their labels and order:\n{}",
        files.len(),
        files.iter().copied().collect::<Vec<_>>().join(", "),
        found
            .iter()
            .map(|(_, l)| l.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// F-12a (guard): concrete adapters are built in the composition root. In
/// `web`, only `startup.rs` names `infrastructure::`; test code excepted.
#[test]
fn tc_13_only_startup_names_infrastructure_in_web() {
    assert_absent_in(
        &web_code_under("", false),
        &["infrastructure::"],
        &["web/src/startup.rs"],
        "only the composition root (web/src/startup.rs, build_state's Wiring) names a \
         concrete adapter; the rest of web gets it through a port",
    );
}

/// F-12b (guard): the JSON handlers never import page modules; what both use
/// lives in a module both import.
#[test]
fn tc_14_handlers_never_import_pages() {
    assert_absent_in(
        &web_code_under("handlers/", false),
        &["crate::pages", "pages::"],
        &[],
        "handlers must not reach into web::pages; move what both share into a module \
         both use",
    );
}

/// F-14 (guard): a `fn`, `const` or `static` of a library crate is `pub` only
/// when another crate names it (another library, a binary's `main.rs`, the
/// integration tests); otherwise it is `pub(crate)` or private, so rustc's
/// dead_code lint sees it. Name-based: an item counts as used when its name
/// is an identifier in another crate's code (comments and strings left out,
/// test code included). Items under `#[cfg(test)]` are not checked.
///
/// Types (`struct`, `enum`, `trait`, `type`) are left to rustc: another crate
/// often reaches one only through a public signature (a use case's return
/// type, a field of `AppState`) without writing its name, and must keep it
/// `pub`, which a name-based scan cannot see. rustc's `private_interfaces`
/// lint refuses a crate-private type in a public signature and `dead_code`
/// flags an unused crate-private one; the CI's `cargo clippy --workspace
/// --all-targets -- -D warnings` denies both (test-plan D-1).
#[test]
fn tc_15_pub_items_are_used_outside_their_crate() {
    use std::collections::BTreeSet;
    const LIBRARIES: [&str; 5] = [
        "domain",
        "application",
        "infrastructure",
        "web",
        "../migration",
    ];
    // Binaries are crates of their own beside their package's library.
    const BINARIES: [&str; 2] = ["web/src/main.rs", "../migration/src/main.rs"];
    // (crate, item, reason): kept `pub` though no other crate names it.
    const ALLOWED: &[(&str, &str, &str)] = &[];
    const SHOWN: usize = 100;

    let token = regex::Regex::new(r"[A-Za-z_][A-Za-z0-9_]*").unwrap();
    let idents_of = |src: &str| -> BTreeSet<String> {
        token
            .find_iter(&blank_comments(src, false))
            .map(|m| m.as_str().to_string())
            .collect()
    };
    // (crate, every identifier its code names, its tests included)
    let mut namers: Vec<(String, BTreeSet<String>)> = Vec::new();
    let mut libraries: Vec<(&str, Vec<(String, String)>)> = Vec::new();
    for name in LIBRARIES {
        let (bins, lib): (Vec<_>, Vec<_>) = sources(name)
            .into_iter()
            .partition(|(f, _)| BINARIES.contains(&f.as_str()));
        for (file, src) in &bins {
            namers.push((file.clone(), idents_of(src)));
        }
        namers.push((
            name.to_string(),
            lib.iter().flat_map(|(_, s)| idents_of(s)).collect(),
        ));
        libraries.push((name, lib));
    }
    namers.push((
        "tests".to_string(),
        files_under("tests", &["rs"])
            .iter()
            .flat_map(|(_, s)| idents_of(s))
            .collect(),
    ));

    let item = regex::Regex::new(
        r#"\bpub\s+(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*(fn|const|static)\s+([A-Za-z_][A-Za-z0-9_]*)"#,
    )
    .unwrap();
    let mut unused = Vec::new();
    let mut declared = 0;
    for (name, files) in &libraries {
        for (file, src) in files {
            let code = production_code(src, false);
            for c in item.captures_iter(&code) {
                declared += 1;
                let ident = &c[2];
                let named_elsewhere = namers
                    .iter()
                    .any(|(other, idents)| other != name && idents.contains(ident));
                let allowed = ALLOWED.iter().any(|(k, i, _)| k == name && *i == ident);
                if !named_elsewhere && !allowed {
                    let line = line_of(&code, c.get(0).unwrap().start());
                    unused.push(format!("{file}:{line}: pub {} {ident}", &c[1]));
                }
            }
        }
    }
    assert!(declared > 500, "read only {declared} pub items");
    assert!(
        unused.is_empty(),
        "{} of {declared} pub items of domain, application, infrastructure, web and \
         migration are named by no other crate; make them pub(crate) or private (and \
         remove what then shows up dead), or allow one in ALLOWED with its reason. \
         The first {}:\n{}",
        unused.len(),
        SHOWN.min(unused.len()),
        unused
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
