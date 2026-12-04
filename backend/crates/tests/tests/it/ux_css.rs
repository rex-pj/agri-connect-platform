//! UX rules a markup crawl cannot see: colours, sizes and widths, read from
//! the stylesheets and the templates.
//!
//! A small cascade model computes an element's style from its classes and
//! the classes of its ancestors in its template: Bootstrap's stylesheet, then
//! `app.css` (the order `layouts/base.html` loads them); class, tag, `:root`
//! and descendant selectors (a child `>` is read as a descendant); selectors
//! with states, attributes or sibling combinators are left out (they style a
//! hover, a checked box, a sibling, not the element at rest); `!important`,
//! specificity and source order; `var()` with fallbacks; `@media` and
//! `@container` by width. Tera is read with every `if` false and its `else`
//! taken, so a template parses as plain HTML.
//!
//! Text widths need the font's metrics, which the test cannot read from the
//! WOFF2 files (no font parser in the workspace). Where a width matters the
//! test takes a lower bound that holds for any bold sans-serif: a failure is
//! then certain, never a guess at a font.
//!
//! No database: these run in the plain `cargo test`.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use regex::{Captures, Regex};
use scraper::{ElementRef, Html, Selector};

fn web_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("web")
}

fn read(rel: &str) -> String {
    fs::read_to_string(web_dir().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The widths the profile checks: the low-end Android phone and a desktop.
pub(crate) const PHONE_PX: f64 = 360.0;
pub(crate) const DESKTOP_PX: f64 = 1280.0;

/// WCAG 2.x 1.4.3: normal text, and large text (24 px, or 18.66 px bold).
const CONTRAST_NORMAL: f64 = 4.5;
const CONTRAST_LARGE: f64 = 3.0;
const LARGE_PX: f64 = 24.0;
const LARGE_BOLD_PX: f64 = 18.66;

// ── Stylesheet model ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct Decl {
    prop: String,
    value: String,
    important: bool,
}

#[derive(Debug, Clone, Default)]
struct Compound {
    tag: Option<String>,
    classes: Vec<String>,
    root: bool,
}

#[derive(Debug, Clone)]
struct Complex {
    /// From the outermost ancestor to the subject.
    compounds: Vec<Compound>,
    spec: (u32, u32, u32),
}

#[derive(Debug, Clone, Copy)]
enum Feature {
    MinW(f64),
    MaxW(f64),
    Yes,
    No,
}

#[derive(Debug)]
enum Cond {
    /// Any of the lists holds when every feature in it holds.
    Media(Vec<Vec<Feature>>),
    /// `None`: a named container, never the one the test models.
    Container(Option<Vec<Feature>>),
    Always,
}

#[derive(Debug)]
struct Rule {
    conds: Vec<Cond>,
    selectors: Vec<Complex>,
    decls: Vec<Decl>,
}

#[derive(Debug, Clone, Copy)]
struct Ctx {
    viewport: f64,
    /// The content width of the nearest size container, when one is modelled.
    container: Option<f64>,
}

impl Ctx {
    fn at(viewport: f64) -> Self {
        Ctx {
            viewport,
            container: None,
        }
    }
}

/// An element: its tag and classes. A path is the element, then its
/// ancestors nearest first.
#[derive(Debug, Clone)]
struct El {
    tag: String,
    classes: Vec<String>,
}

impl El {
    fn new(tag: &str, classes: &str) -> Self {
        El {
            tag: tag.to_string(),
            classes: classes.split_whitespace().map(String::from).collect(),
        }
    }
}

fn document_root() -> Vec<El> {
    vec![El::new("body", ""), El::new("html", "")]
}

/// Splits at top-level `sep` (outside brackets and quotes).
fn split_top(s: &str, is_sep: impl Fn(char) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in s.chars() {
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                cur.push(ch);
            }
            '(' | '[' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(ch);
            }
            c if depth == 0 && is_sep(c) => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
            }
            c => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn parse_compound(s: &str, spec: &mut (u32, u32, u32)) -> Option<Compound> {
    let chars: Vec<char> = s.chars().collect();
    let ident = |i: &mut usize| -> String {
        let start = *i;
        while *i < chars.len()
            && (chars[*i].is_alphanumeric() || chars[*i] == '-' || chars[*i] == '_')
        {
            *i += 1;
        }
        chars[start..*i].iter().collect()
    };
    let mut c = Compound::default();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => i += 1,
            '.' => {
                i += 1;
                c.classes.push(ident(&mut i));
                spec.1 += 1;
            }
            ':' => {
                i += 1;
                if ident(&mut i) == "root" && i == chars.len() {
                    c.root = true;
                    spec.1 += 1;
                } else {
                    return None;
                }
            }
            ch if ch.is_alphabetic() => {
                c.tag = Some(ident(&mut i).to_lowercase());
                spec.2 += 1;
            }
            // ids, attributes, escapes: never the elements these tests model.
            _ => return None,
        }
    }
    Some(c)
}

fn parse_complex(sel: &str) -> Option<Complex> {
    if sel.contains('+') || sel.contains('~') {
        return None;
    }
    let mut spec = (0, 0, 0);
    let compounds = split_top(sel, |c| c.is_whitespace() || c == '>')
        .iter()
        .map(|p| parse_compound(p, &mut spec))
        .collect::<Option<Vec<_>>>()?;
    (!compounds.is_empty()).then_some(Complex { compounds, spec })
}

fn media_px(v: &str) -> f64 {
    let v = v.trim();
    if let Some(n) = v.strip_suffix("px") {
        n.parse().unwrap_or(f64::NAN)
    } else if let Some(n) = v.strip_suffix("em") {
        n.trim_end_matches('r').parse::<f64>().unwrap_or(f64::NAN) * 16.0
    } else {
        f64::NAN
    }
}

fn features(text: &str) -> Vec<Feature> {
    let re = Regex::new(r"\(([^()]*)\)").unwrap();
    re.captures_iter(text)
        .map(|c| {
            let f = c[1].replace(char::is_whitespace, "").to_lowercase();
            if let Some(v) = f.strip_prefix("min-width:") {
                Feature::MinW(media_px(v))
            } else if let Some(v) = f.strip_prefix("max-width:") {
                Feature::MaxW(media_px(v))
            } else if f == "prefers-reduced-motion:no-preference" || f == "scripting:enabled" {
                Feature::Yes
            } else {
                Feature::No
            }
        })
        .collect()
}

fn parse_cond(prelude: &str) -> Cond {
    let p = prelude.to_lowercase();
    if let Some(rest) = p.strip_prefix("@media") {
        Cond::Media(
            split_top(rest, |c| c == ',')
                .iter()
                .map(|part| {
                    if part.contains("print") || part.starts_with("not ") {
                        vec![Feature::No]
                    } else {
                        features(part)
                    }
                })
                .collect(),
        )
    } else if let Some(rest) = p.strip_prefix("@container") {
        let rest = rest.trim();
        Cond::Container(rest.starts_with('(').then(|| features(rest)))
    } else {
        Cond::Always
    }
}

fn features_hold(fs: &[Feature], w: f64) -> bool {
    fs.iter().all(|f| match *f {
        Feature::MinW(n) => w >= n,
        Feature::MaxW(n) => w <= n,
        Feature::Yes => true,
        Feature::No => false,
    })
}

fn cond_holds(c: &Cond, ctx: Ctx) -> bool {
    match c {
        Cond::Always => true,
        Cond::Media(any) => any.iter().any(|fs| features_hold(fs, ctx.viewport)),
        Cond::Container(None) => false,
        Cond::Container(Some(fs)) => ctx.container.is_some_and(|w| features_hold(fs, w)),
    }
}

fn parse_decls(body: &str) -> Vec<Decl> {
    split_top(body, |c| c == ';')
        .iter()
        .filter_map(|d| {
            let (prop, value) = d.split_once(':')?;
            let value = value.trim();
            let (value, important) = match value.strip_suffix("!important") {
                Some(v) => (v.trim(), true),
                None => (value, false),
            };
            Some(Decl {
                prop: prop.trim().to_lowercase(),
                value: value.to_string(),
                important,
            })
        })
        .collect()
}

fn skip_block(b: &[u8], i: &mut usize) {
    let mut depth = 1;
    while *i < b.len() && depth > 0 {
        match b[*i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        *i += 1;
    }
}

fn parse_block(s: &str, i: &mut usize, conds: &[String], out: &mut Vec<Rule>) {
    let b = s.as_bytes();
    let mut start = *i;
    while *i < b.len() {
        match b[*i] {
            b'{' => {
                let prelude = s[start..*i].trim().to_string();
                *i += 1;
                let nesting = ["@media", "@container", "@supports", "@layer"];
                if nesting.iter().any(|n| prelude.starts_with(n)) {
                    let mut c = conds.to_vec();
                    c.push(prelude);
                    parse_block(s, i, &c, out);
                } else if prelude.starts_with('@') {
                    skip_block(b, i);
                } else {
                    let body_start = *i;
                    while *i < b.len() && b[*i] != b'}' {
                        *i += 1;
                    }
                    let body = &s[body_start..*i];
                    *i += 1;
                    out.push(Rule {
                        conds: conds.iter().map(|c| parse_cond(c)).collect(),
                        selectors: split_top(&prelude, |c| c == ',')
                            .iter()
                            .filter_map(|x| parse_complex(x))
                            .collect(),
                        decls: parse_decls(body),
                    });
                }
                start = *i;
            }
            b'}' => {
                *i += 1;
                return;
            }
            b';' => {
                *i += 1;
                start = *i;
            }
            _ => *i += 1,
        }
    }
}

fn compound_matches(c: &Compound, e: &El) -> bool {
    (!c.root || e.tag == "html")
        && c.tag.as_ref().is_none_or(|t| *t == e.tag)
        && c.classes.iter().all(|k| e.classes.contains(k))
}

fn complex_matches(cx: &Complex, path: &[El]) -> bool {
    let (subject, rest) = cx.compounds.split_last().unwrap();
    if path.is_empty() || !compound_matches(subject, &path[0]) {
        return false;
    }
    let mut k = 1;
    for c in rest.iter().rev() {
        while k < path.len() && !compound_matches(c, &path[k]) {
            k += 1;
        }
        if k >= path.len() {
            return false;
        }
        k += 1;
    }
    true
}

/// A CSS math expression (`calc()`, `min()`, `max()`, `clamp()`, nested,
/// with px, rem, em and plain numbers) in px; `None` for anything else (a
/// percentage, a viewport unit).
fn math_px(v: &str, em: f64, rem: f64) -> Option<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        em: f64,
        rem: f64,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
                self.i += 1;
            }
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            loop {
                self.ws();
                match self.s.get(self.i) {
                    Some(b'+') => {
                        self.i += 1;
                        v += self.term()?;
                    }
                    Some(b'-') => {
                        self.i += 1;
                        v -= self.term()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn term(&mut self) -> Option<f64> {
            let mut v = self.factor()?;
            loop {
                self.ws();
                match self.s.get(self.i) {
                    Some(b'*') => {
                        self.i += 1;
                        v *= self.factor()?;
                    }
                    Some(b'/') => {
                        self.i += 1;
                        v /= self.factor()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        /// The arguments after an opening bracket, to its closing one.
        fn args(&mut self) -> Option<Vec<f64>> {
            let mut out = vec![self.expr()?];
            loop {
                self.ws();
                match self.s.get(self.i) {
                    Some(b',') => {
                        self.i += 1;
                        out.push(self.expr()?);
                    }
                    Some(b')') => {
                        self.i += 1;
                        return Some(out);
                    }
                    _ => return None,
                }
            }
        }
        fn factor(&mut self) -> Option<f64> {
            self.ws();
            let rest = std::str::from_utf8(&self.s[self.i..]).ok()?;
            for f in ["calc(", "max(", "min(", "clamp(", "("] {
                if rest.starts_with(f) {
                    self.i += f.len();
                    let xs = self.args()?;
                    return match (f, xs.len()) {
                        ("max(", _) => xs.into_iter().reduce(f64::max),
                        ("min(", _) => xs.into_iter().reduce(f64::min),
                        ("clamp(", 3) => Some(xs[0].max(xs[1].min(xs[2]))),
                        (_, 1) => Some(xs[0]),
                        _ => None,
                    };
                }
            }
            let start = self.i;
            if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
                self.i += 1;
            }
            while self
                .s
                .get(self.i)
                .is_some_and(|b| b.is_ascii_digit() || *b == b'.')
            {
                self.i += 1;
            }
            let n: f64 = std::str::from_utf8(&self.s[start..self.i])
                .ok()?
                .parse()
                .ok()?;
            let unit = self.i;
            while self
                .s
                .get(self.i)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'%')
            {
                self.i += 1;
            }
            match &self.s[unit..self.i] {
                b"" | b"px" => Some(n),
                b"rem" => Some(n * self.rem),
                b"em" => Some(n * self.em),
                _ => None,
            }
        }
    }
    let mut p = P {
        s: v.trim().as_bytes(),
        i: 0,
        em,
        rem,
    };
    let x = p.expr()?;
    p.ws();
    (p.i == p.s.len()).then_some(x)
}

fn length(v: &str, em: f64, rem: f64) -> Option<f64> {
    let v = v.trim();
    let num = |s: &str| s.trim().parse::<f64>().ok();
    if v.contains('(') {
        return math_px(v, em, rem);
    }
    if v == "0" {
        Some(0.0)
    } else if let Some(n) = v.strip_suffix("rem") {
        num(n).map(|x| x * rem)
    } else if let Some(n) = v.strip_suffix("em") {
        num(n).map(|x| x * em)
    } else if let Some(n) = v.strip_suffix("px") {
        num(n)
    } else {
        None
    }
}

type Rgba = [f64; 4];

fn parse_color(v: &str) -> Option<Rgba> {
    let v = v.trim().to_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let hex: String = if hex.len() == 3 {
            hex.chars().flat_map(|c| [c, c]).collect()
        } else {
            hex.to_string()
        };
        let ch = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(f64::from);
        let a = if hex.len() == 8 { ch(6)? / 255.0 } else { 1.0 };
        return Some([ch(0)?, ch(2)?, ch(4)?, a]);
    }
    if let Some(inner) = v
        .strip_prefix("rgba(")
        .or_else(|| v.strip_prefix("rgb("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let n: Vec<f64> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
            .filter(|x| !x.is_empty())
            .map(|x| x.parse().ok())
            .collect::<Option<_>>()?;
        return Some([n[0], n[1], n[2], n.get(3).copied().unwrap_or(1.0)]);
    }
    match v.as_str() {
        "white" => Some([255.0, 255.0, 255.0, 1.0]),
        "black" => Some([0.0, 0.0, 0.0, 1.0]),
        _ => None,
    }
}

fn luminance(c: [f64; 3]) -> f64 {
    let lin = |x: f64| {
        let s = x / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The contrast of `fg` (alpha blended) on an opaque `bg`.
fn contrast(fg: Rgba, bg: Rgba) -> f64 {
    let a = fg[3];
    let blend = |i: usize| a * fg[i] + (1.0 - a) * bg[i];
    let (l1, l2) = (
        luminance([blend(0), blend(1), blend(2)]),
        luminance([bg[0], bg[1], bg[2]]),
    );
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

struct Sheet {
    rules: Vec<Rule>,
    /// The rules declaring each property, in source order (a rendered page
    /// asks about thousands of elements).
    by_prop: std::collections::HashMap<String, Vec<usize>>,
}

type Key = (bool, (u32, u32, u32), usize, usize);

impl Sheet {
    fn get() -> &'static Sheet {
        static SHEET: OnceLock<Sheet> = OnceLock::new();
        SHEET.get_or_init(|| {
            let comments = Regex::new(r"(?s)/\*.*?\*/").unwrap();
            let mut rules = Vec::new();
            for file in [
                "static/vendor/bootstrap-5.3.8/bootstrap.min.css",
                "static/css/app.css",
            ] {
                let css = comments.replace_all(&read(file), "").into_owned();
                let mut i = 0;
                parse_block(&css, &mut i, &[], &mut rules);
            }
            let mut by_prop = std::collections::HashMap::<String, Vec<usize>>::new();
            for (ri, r) in rules.iter().enumerate() {
                for d in &r.decls {
                    let list = by_prop.entry(d.prop.clone()).or_default();
                    if list.last() != Some(&ri) {
                        list.push(ri);
                    }
                }
            }
            Sheet { rules, by_prop }
        })
    }

    /// The winning declaration among `props` for the element at `path[0]`.
    fn winner(&self, props: &[&str], path: &[El], ctx: Ctx) -> Option<(String, String)> {
        let mut best: Option<(Key, &Decl)> = None;
        let mut candidates: Vec<usize> = props
            .iter()
            .filter_map(|p| self.by_prop.get(*p))
            .flatten()
            .copied()
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        for ri in candidates {
            let r = &self.rules[ri];
            if !r.conds.iter().all(|c| cond_holds(c, ctx)) {
                continue;
            }
            let Some(spec) = r
                .selectors
                .iter()
                .filter(|s| complex_matches(s, path))
                .map(|s| s.spec)
                .max()
            else {
                continue;
            };
            for (di, d) in r.decls.iter().enumerate() {
                if props.contains(&d.prop.as_str()) {
                    let key = (d.important, spec, ri, di);
                    if best.as_ref().is_none_or(|(k, _)| key > *k) {
                        best = Some((key, d));
                    }
                }
            }
        }
        best.map(|(_, d)| (d.prop.clone(), d.value.clone()))
    }

    /// A custom property, inherited.
    fn custom(&self, name: &str, path: &[El], ctx: Ctx, depth: usize) -> Option<String> {
        (0..path.len()).find_map(|k| {
            self.winner(&[name], &path[k..], ctx)
                .map(|(_, v)| self.resolve(&v, &path[k..], ctx, depth + 1))
        })
    }

    fn resolve(&self, v: &str, path: &[El], ctx: Ctx, depth: usize) -> String {
        assert!(depth < 40, "var() loop resolving {v}");
        let mut out = String::new();
        let mut rest = v;
        while let Some(pos) = rest.find("var(") {
            out.push_str(&rest[..pos]);
            let b = rest.as_bytes();
            let (mut d, mut j) = (1, pos + 4);
            while j < b.len() && d > 0 {
                match b[j] {
                    b'(' => d += 1,
                    b')' => d -= 1,
                    _ => {}
                }
                j += 1;
            }
            let inner = &rest[pos + 4..j - 1];
            let (name, fallback) = match inner.split_once(',') {
                Some((n, f)) => (n.trim(), Some(f.trim())),
                None => (inner.trim(), None),
            };
            let val = self
                .custom(name, path, ctx, depth)
                .or_else(|| fallback.map(|f| self.resolve(f, path, ctx, depth + 1)))
                .unwrap_or_default();
            out.push_str(&val);
            rest = &rest[j..];
        }
        out.push_str(rest);
        out.trim().to_string()
    }

    /// The resolved winning value, from the element or (inherited) an ancestor.
    fn value(&self, props: &[&str], path: &[El], ctx: Ctx, inherited: bool) -> Option<String> {
        for k in 0..path.len() {
            if let Some((_, v)) = self.winner(props, &path[k..], ctx) {
                let v = self.resolve(&v, &path[k..], ctx, 0);
                if v != "inherit" {
                    return Some(v);
                }
            } else if !inherited {
                return None;
            }
        }
        None
    }

    fn root_px(&self, ctx: Ctx) -> f64 {
        let root = [El::new("html", "")];
        self.winner(&["font-size"], &root, ctx)
            .and_then(|(_, v)| length(&self.resolve(&v, &root, ctx, 0), 16.0, 16.0))
            .unwrap_or(16.0)
    }

    fn font_px(&self, path: &[El], ctx: Ctx) -> f64 {
        let parent = || {
            if path.len() > 1 {
                self.font_px(&path[1..], ctx)
            } else {
                self.root_px(ctx)
            }
        };
        match self.value(&["font-size"], path, ctx, false) {
            None => parent(),
            Some(v) => length(&v, parent(), self.root_px(ctx))
                .unwrap_or_else(|| panic!("font-size `{v}` of {:?}", path[0])),
        }
    }

    fn weight(&self, path: &[El], ctx: Ctx) -> f64 {
        let parent = || {
            if path.len() > 1 {
                self.weight(&path[1..], ctx)
            } else {
                400.0
            }
        };
        match self.value(&["font-weight"], path, ctx, false).as_deref() {
            None => parent(),
            Some("normal") => 400.0,
            Some("bold") => 700.0,
            Some("bolder") => {
                if parent() < 550.0 {
                    700.0
                } else {
                    900.0
                }
            }
            Some("lighter") => 300.0,
            Some(n) => n
                .parse()
                .unwrap_or_else(|_| panic!("font-weight `{n}` of {:?}", path[0])),
        }
    }

    fn color(&self, path: &[El], ctx: Ctx) -> Rgba {
        match self.value(&["color"], path, ctx, false) {
            Some(v) if v.eq_ignore_ascii_case("currentcolor") => self.color(&path[1..], ctx),
            Some(v) => parse_color(&v).unwrap_or_else(|| panic!("colour `{v}` of {:?}", path[0])),
            None if path.len() > 1 => self.color(&path[1..], ctx),
            None => [0.0, 0.0, 0.0, 1.0],
        }
    }

    /// A length on one side from a box shorthand (`padding`, `border-width`)
    /// or its logical (`*-inline`) and side longhands, whichever wins.
    fn side_px(&self, path: &[El], ctx: Ctx, family: &str, side: &str) -> f64 {
        let (short, inline, long) = match family {
            "padding" => (
                "padding".to_string(),
                "padding-inline".to_string(),
                format!("padding-{side}"),
            ),
            _ => (
                "border-width".to_string(),
                "border-inline-width".to_string(),
                format!("border-{side}-width"),
            ),
        };
        let border_short = format!("border-{side}");
        let mut props = vec![short.as_str(), inline.as_str(), long.as_str()];
        if family == "border" {
            props.extend(["border", border_short.as_str()]);
        }
        let Some((prop, raw)) = self.winner(&props, path, ctx) else {
            return 0.0;
        };
        let v = self.resolve(&raw, path, ctx, 0);
        let parts = split_top(&v, char::is_whitespace);
        let em = self.font_px(path, ctx);
        let rem = self.root_px(ctx);
        let len = |s: &str| {
            length(s, em, rem).unwrap_or_else(|| panic!("`{prop}: {v}` of {:?}", path[0]))
        };
        if prop == "border" || prop == border_short {
            return parts
                .iter()
                .find_map(|p| match p.as_str() {
                    "none" | "hidden" => Some(0.0),
                    p => length(p, em, rem),
                })
                .unwrap_or(0.0);
        }
        let pick = if prop == short {
            let i = match (parts.len(), side) {
                (1, _) => 0,
                (2 | 3, _) => 1,
                (_, "left") => 3,
                _ => 1,
            };
            &parts[i]
        } else if prop == inline {
            &parts[if side == "right" && parts.len() > 1 {
                1
            } else {
                0
            }]
        } else {
            &parts[0]
        };
        len(pick)
    }

    fn sides_px(&self, path: &[El], ctx: Ctx, family: &str) -> f64 {
        self.side_px(path, ctx, family, "left") + self.side_px(path, ctx, family, "right")
    }
}

// ── Templates ───────────────────────────────────────────────────────────────

/// Stands for a price where a template prints one (`| vnd`, `| price_note`).
const PRICE_MARK: &str = "\u{a7}PRICE\u{a7}";

/// A class value with every Tera `if` false (its `else` taken), a button's
/// `btn-outline-{{ tone }}` as the amber one (record headers pass
/// "warning"), and any other expression dropped.
fn class_value(v: &str) -> String {
    let cond = Regex::new(
        r"(?s)\{%-?\s*if\b.*?%\}(.*?)(?:\{%-?\s*else\s*-?%\}(.*?))?\{%-?\s*endif\s*-?%\}",
    )
    .unwrap();
    let v = cond.replace_all(v, |c: &Captures| {
        c.get(2).map_or("", |m| m.as_str()).to_string()
    });
    let tone = Regex::new(r"btn-outline-\{\{.*?\}\}").unwrap();
    let v = tone.replace_all(&v, "btn-outline-warning");
    Regex::new(r"(?s)\{\{.*?\}\}|\{%.*?%\}")
        .unwrap()
        .replace_all(&v, " ")
        .into_owned()
}

/// A template with its comments gone and its class values made plain; the
/// other Tera expressions are kept.
fn classes_plain(src: &str) -> String {
    let src = Regex::new(r"(?s)\{#.*?#\}").unwrap().replace_all(src, "");
    Regex::new(r#"class="((?:[^"{]|\{\{.*?\}\}|\{%.*?%\})*)""#)
        .unwrap()
        .replace_all(&src, |c: &Captures| {
            format!("class=\"{}\"", class_value(&c[1]))
        })
        .into_owned()
}

/// A template as plain HTML: classes made plain, a printed price marked,
/// every other Tera tag dropped.
fn template_html(src: &str) -> Html {
    let s = classes_plain(src);
    let s = Regex::new(r"\{\{[^}]*\|\s*(vnd|price_note)\b[^}]*\}\}")
        .unwrap()
        .replace_all(&s, PRICE_MARK);
    let s = Regex::new(r"(?s)\{\{.*?\}\}|\{%.*?%\}")
        .unwrap()
        .replace_all(&s, "");
    Html::parse_document(&s)
}

fn templates() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "html") {
                out.push(p);
            }
        }
    }
    let root = web_dir().join("templates");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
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

fn path_of(el: ElementRef) -> Vec<El> {
    let to_el = |e: ElementRef| El {
        tag: e.value().name().to_string(),
        classes: e.value().classes().map(String::from).collect(),
    };
    let mut p = vec![to_el(el)];
    p.extend(el.ancestors().filter_map(ElementRef::wrap).map(to_el));
    p
}

fn describe(file: &str, path: &[El]) -> String {
    format!(
        "{file}: <{} class=\"{}\">",
        path[0].tag,
        path[0].classes.join(" ")
    )
}

fn white() -> Rgba {
    [255.0, 255.0, 255.0, 1.0]
}

// ── F2: the call button's number fits its card at 360 px ────────────────────

/// The longest label a call button shows: a Vietnamese mobile number, ten
/// digits, as the `phone` filter groups it (4-3-3).
const LONGEST_PHONE_LABEL: &str = "0909 300 200";

/// Lower bounds of a bold sans-serif's advances, in em: tabular figures and
/// the word space. Arial Bold, the narrowest of the stack's fallbacks, has
/// 0.556 em figures and a 0.278 em space; Be Vietnam Pro is wider. A label
/// that overflows at these widths overflows in every font of the stack.
const DIGIT_EM_MIN: f64 = 0.55;
const SPACE_EM_MIN: f64 = 0.25;

/// Font Awesome 6 Solid draws `fa-phone` 512 units wide on its 512-unit em.
const PHONE_GLYPH_EM: f64 = 1.0;

/// The least width the call button's content (icon, gap, number) takes at
/// `ctx`, and the content box the button gives it.
fn call_button_fit(button: &[El], content_w: f64, sheet: &Sheet) -> (f64, String) {
    let ctx = Ctx {
        viewport: PHONE_PX,
        container: Some(content_w),
    };
    let mut num = vec![El::new("span", "btn-call__num")];
    num.extend_from_slice(button);
    let mut icon = vec![El::new("span", "btn-call__icon")];
    icon.extend_from_slice(button);

    let num_px = sheet.font_px(&num, ctx);
    let spacing = sheet
        .value(&["letter-spacing"], &num, ctx, true)
        .and_then(|v| length(&v, num_px, sheet.root_px(ctx)))
        .unwrap_or(0.0);
    let chars = LONGEST_PHONE_LABEL.chars().count() as f64;
    let digits = LONGEST_PHONE_LABEL
        .chars()
        .filter(char::is_ascii_digit)
        .count() as f64;
    let spaces = chars - digits;
    let text = num_px * (digits * DIGIT_EM_MIN + spaces * SPACE_EM_MIN) + spacing * chars;

    let icon_shown = sheet.value(&["display"], &icon, ctx, false).as_deref() != Some("none");
    let (icon_w, gap) = if icon_shown {
        let icon_px = sheet.font_px(&icon, ctx);
        let w = match sheet.value(&["width"], &icon, ctx, false) {
            None => icon_px * PHONE_GLYPH_EM,
            Some(v) if v == "auto" => icon_px * PHONE_GLYPH_EM,
            Some(v) => length(&v, icon_px, sheet.root_px(ctx)).unwrap(),
        };
        let gap = sheet
            .value(&["gap", "column-gap"], button, Ctx::at(PHONE_PX), false)
            .map(|v| {
                let parts = split_top(&v, char::is_whitespace);
                let col = parts.last().unwrap().clone();
                length(&col, num_px, sheet.root_px(ctx)).unwrap()
            })
            .unwrap_or(0.0);
        (w, gap)
    } else {
        (0.0, 0.0)
    };
    let need = icon_w + gap + text;
    (
        need,
        format!(
            "icon {icon_w:.1} + gap {gap:.1} + \"{LONGEST_PHONE_LABEL}\" at {num_px:.2} px \
             (at least {text:.1})"
        ),
    )
}

/// F2 (AC-UX-C-04): the formatted number, the call button's label, shows
/// whole on every card grid at 360 px. Model: a list sits in a section padded
/// by `--gutter`; a Bootstrap row of the grid's phone columns and gutter;
/// the card's border and body padding; the button fills the body (`d-grid`)
/// and is its own size container, so its content box is what the container
/// queries see and what the icon, the gap and the number must fit in.
#[test]
fn tc_1_the_call_button_number_fits_the_narrowest_card_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let grid = Regex::new(r#"<div class="(row(?: [^"]*)?)">"#).unwrap();
    let col = Regex::new(r#"<div class="(col\b[^"]*)">"#).unwrap();
    let card_call = Regex::new(r"(\w+_card)\(").unwrap();
    let article = Regex::new(r#"<article class="([^"]*)""#).unwrap();
    let body = Regex::new(r#"class="(card-body\b[^"]*)""#).unwrap();
    // A card's `card_call` shows the number once revealed.
    let button = Regex::new(r#"(?:call_button|card_call)\([^)]*class="([^"]*)""#).unwrap();

    let all: Vec<(String, String)> = templates()
        .into_iter()
        .map(|(f, s)| (f, classes_plain(&s)))
        .collect();
    let source = |rel: &str| all.iter().find(|(f, _)| f == rel).map(|(_, s)| s.clone());

    let gutter = length(
        &sheet.resolve("var(--gutter)", &document_root(), ctx, 0),
        16.0,
        sheet.root_px(ctx),
    )
    .expect("--gutter at 360 px");

    let mut checked = 0;
    let mut problems = Vec::new();
    for (file, src) in &all {
        for m in grid.captures_iter(src) {
            let after = &src[m.get(0).unwrap().end()..];
            let snippet: String = after.chars().take(400).collect();
            let organism = match card_call.captures(&snippet) {
                Some(c) => format!("organisms/{}.html", &c[1]),
                None if snippet.contains("<article class=\"card") => file.clone(),
                None => continue,
            };
            let Some(card_src) = source(&organism) else {
                continue;
            };
            let Some(btn) = button.captures(&card_src) else {
                continue;
            };
            let col_classes = col
                .captures(&snippet)
                .map_or("col".to_string(), |c| c[1].to_string());

            let mut row = vec![El::new("div", &m[1])];
            row.extend(document_root());
            let mut col_path = vec![El::new("div", &col_classes)];
            col_path.extend(row.clone());
            let mut card = vec![El::new("article", &article.captures(&card_src).unwrap()[1])];
            card.extend(col_path.clone());
            let mut card_body = vec![El::new("div", &body.captures(&card_src).unwrap()[1])];
            card_body.extend(card.clone());
            let mut btn_path = vec![El::new("a", &btn[1]), El::new("div", "d-grid")];
            btn_path.extend(card_body.clone());

            let pct: f64 = sheet
                .value(&["width"], &col_path, ctx, false)
                .and_then(|w| w.strip_suffix('%').and_then(|n| n.parse().ok()))
                .unwrap_or(100.0);
            let gx = length(
                &sheet.custom("--bs-gutter-x", &row, ctx, 0).unwrap(),
                16.0,
                sheet.root_px(ctx),
            )
            .unwrap();
            let cell = pct / 100.0 * (PHONE_PX - 2.0 * gutter + gx) - gx;
            let button_w = cell
                - sheet.sides_px(&card, ctx, "border")
                - sheet.sides_px(&card_body, ctx, "padding");
            let content_w = button_w
                - sheet.sides_px(&btn_path, ctx, "border")
                - sheet.sides_px(&btn_path, ctx, "padding");
            let (need, how) = call_button_fit(&btn_path, content_w, sheet);
            checked += 1;
            if need > content_w + 0.01 {
                problems.push(format!(
                    "{file}: grid `{}` of {organism}: cell {cell:.1} px, button {button_w:.1} px, \
                     content box {content_w:.1} px, but the label needs at least {need:.1} px \
                     ({how}): over by {:.1} px",
                    &m[1],
                    need - content_w
                ));
            }
        }
    }
    assert!(checked > 0, "no card grid with a call button was found");
    assert!(
        problems.is_empty(),
        "the call button's number does not fit its card at {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}

// ── F3: amber outline buttons have readable text ────────────────────────────

/// F3 (AC-UX-C-03): every amber outline button (`btn-outline-warning`, and
/// a record header's `btn-outline-{{ tone }}` given "warning") draws its
/// label at 4.5:1 or more on the white card it sits on, at 360 and 1280 px.
/// Bootstrap's own amber (#ffc107) is 1.6:1.
#[test]
fn tc_2_every_amber_outline_button_has_readable_text() {
    let sheet = Sheet::get();
    let sel = Selector::parse(".btn-outline-warning").unwrap();
    let mut checked = 0;
    let mut problems = Vec::new();
    for (file, src) in templates() {
        let doc = template_html(&src);
        for el in doc.select(&sel) {
            let path = path_of(el);
            checked += 1;
            for width in [PHONE_PX, DESKTOP_PX] {
                let c = sheet.color(&path, Ctx::at(width));
                let ratio = contrast(c, white());
                if ratio < CONTRAST_NORMAL {
                    problems.push(format!(
                        "{} at {width} px: text rgb({:.0}, {:.0}, {:.0}) is {ratio:.2}:1 on white",
                        describe(&file, &path),
                        c[0],
                        c[1],
                        c[2]
                    ));
                }
            }
        }
    }
    assert!(checked > 0, "no amber outline button was found");
    assert!(
        problems.is_empty(),
        "amber outline buttons under {CONTRAST_NORMAL}:1:\n{}",
        problems.join("\n")
    );
}

// ── F4: a price reads at 4.5:1 at the size it is drawn ──────────────────────

/// F4: a price is drawn at the contrast its size needs (WCAG 1.4.3: 4.5:1,
/// or 3:1 from 24 px, or 18.66 px bold) on a white card, at 360 and 1280 px.
/// The prices are every element a rule colours with a `--price*` token, and
/// every element that prints a price (`| vnd`, `| price_note`) and is named
/// as one (`__price`, `__amount`), whatever colour it is given.
#[test]
fn tc_3_every_price_reads_at_the_contrast_its_size_needs() {
    let sheet = Sheet::get();
    let priced: Vec<&Complex> = sheet
        .rules
        .iter()
        .filter(|r| {
            r.decls
                .iter()
                .any(|d| d.prop == "color" && d.value.contains("var(--price"))
        })
        .flat_map(|r| r.selectors.iter())
        .collect();
    let any = Selector::parse("body *").unwrap();
    let mut checked = 0;
    let mut problems = Vec::new();
    for (file, src) in templates() {
        let doc = template_html(&src);
        for el in doc.select(&any) {
            let path = path_of(el);
            let by_token = priced.iter().any(|s| complex_matches(s, &path));
            let prints_price = el
                .children()
                .filter_map(|n| n.value().as_text())
                .any(|t| t.contains(PRICE_MARK));
            let named = path[0]
                .classes
                .iter()
                .any(|c| c.contains("__price") || c.contains("__amount"));
            if !(by_token || (prints_price && named)) {
                continue;
            }
            checked += 1;
            for width in [PHONE_PX, DESKTOP_PX] {
                let ctx = Ctx::at(width);
                let c = sheet.color(&path, ctx);
                let px = sheet.font_px(&path, ctx);
                let weight = sheet.weight(&path, ctx);
                let large = px >= LARGE_PX || (px >= LARGE_BOLD_PX && weight >= 700.0);
                let need = if large {
                    CONTRAST_LARGE
                } else {
                    CONTRAST_NORMAL
                };
                let ratio = contrast(c, white());
                if ratio < need {
                    problems.push(format!(
                        "{} at {width} px: rgb({:.0}, {:.0}, {:.0}) at {px:.2} px weight \
                         {weight:.0} is {ratio:.2}:1 on white, needs {need}:1",
                        describe(&file, &path),
                        c[0],
                        c[1],
                        c[2]
                    ));
                }
            }
        }
    }
    assert!(checked > 0, "no price was found in the templates");
    problems.dedup();
    assert!(
        problems.is_empty(),
        "prices under the contrast their size needs:\n{}",
        problems.join("\n")
    );
}

// ── F6: the admin user page's permission tags fit 360 px ────────────────────

/// A lower bound of a bold sans-serif's average advance over a sentence, in
/// em (Arial Bold averages about 0.55 em over lower-case text and spaces).
const TEXT_EM_MIN: f64 = 0.45;

/// The permission names of a locale file (`[text.permission]`).
fn permission_names(locale: &str) -> Vec<String> {
    let src = read(&format!("locales/{locale}.toml"));
    let start = src
        .find("[text.permission]")
        .expect("[text.permission] section");
    let section = &src[start + "[text.permission]".len()..];
    let section = &section[..section.find("\n[").unwrap_or(section.len())];
    let line = Regex::new(r#"(?m)^\s*"[^"]+"\s*=\s*"([^"]*)""#).unwrap();
    line.captures_iter(section)
        .map(|c| c[1].to_string())
        .collect()
}

/// F6: no sideways scroll at 360 px on `/admin/users/{id}`. A permission tag
/// either wraps its name or the name fits the page's content width: at most
/// 360 px less the admin body's side padding (the section's own padding and
/// border only narrow it further). The name's width is a lower bound
/// (`TEXT_EM_MIN`), so a tag reported here overflows in every font.
#[test]
fn tc_4_the_admin_user_permission_tags_fit_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let doc = template_html(&read("templates/pages/admin/user.html"));
    let sel = Selector::parse(".perm-chips .ac-tag").unwrap();
    let tags: Vec<_> = doc.select(&sel).collect();
    assert!(
        !tags.is_empty(),
        "no permission tag on pages/admin/user.html"
    );

    let mut admin_body = vec![El::new("div", "admin-body")];
    admin_body.extend(document_root());
    let available = PHONE_PX - sheet.sides_px(&admin_body, ctx, "padding");

    let mut problems = Vec::new();
    for el in tags {
        let path = path_of(el);
        let white_space = sheet
            .value(&["white-space"], &path, ctx, true)
            .unwrap_or_else(|| "normal".to_string());
        if !["nowrap", "pre"].contains(&white_space.as_str()) {
            continue;
        }
        let px = sheet.font_px(&path, ctx);
        let frame = sheet.sides_px(&path, ctx, "padding") + sheet.sides_px(&path, ctx, "border");
        for locale in ["vi", "en"] {
            let names = permission_names(locale);
            let longest = names
                .iter()
                .max_by_key(|n| n.chars().count())
                .expect("permission names");
            let width = longest.chars().count() as f64 * TEXT_EM_MIN * px + frame;
            if width > available {
                problems.push(format!(
                    "{locale}: \"{longest}\" in a tag that never wraps (white-space: \
                     {white_space}) is at least {width:.0} px wide at {px:.2} px; the page \
                     content is at most {available:.0} px"
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "pages/admin/user.html scrolls sideways at {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}

// ── F5: a call-to-action's text keeps lines of several words at 360 px ──────

/// A lower bound of a regular-weight sans-serif's average advance over a
/// short run of lower-case words, in em (Arial Regular is about 0.45).
const TEXT_REGULAR_EM_MIN: f64 = 0.40;

/// Font Awesome 6 Solid draws `fa-arrow-right` 448 units wide on its
/// 512-unit em.
const ARROW_GLYPH_EM: f64 = 0.875;

/// The least width `text` takes on one line at `px` and `weight`.
fn text_min_px(text: &str, px: f64, weight: f64) -> f64 {
    let em = if weight >= 600.0 {
        TEXT_EM_MIN
    } else {
        TEXT_REGULAR_EM_MIN
    };
    text.chars().count() as f64 * em * px
}

/// The longest run of two words in `text` (the text itself when it has one
/// word): the least a line of "several words" holds.
fn longest_two_words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 2 {
        return text.trim().to_string();
    }
    words
        .windows(2)
        .map(|w| w.join(" "))
        .max_by_key(|s| s.chars().count())
        .unwrap()
}

/// A column gap of a flex container, in px (0 when it has none).
fn column_gap(sheet: &Sheet, path: &[El], ctx: Ctx) -> f64 {
    sheet
        .value(&["gap", "column-gap"], path, ctx, false)
        .and_then(|v| {
            let parts = split_top(&v, char::is_whitespace);
            let col = parts.last()?.clone();
            length(&col, sheet.font_px(path, ctx), sheet.root_px(ctx))
        })
        .unwrap_or(0.0)
}

/// Whether a flex item may shrink: `flex-shrink`, or the `flex` shorthand.
fn may_shrink(sheet: &Sheet, path: &[El], ctx: Ctx) -> bool {
    match sheet.winner(&["flex-shrink", "flex"], path, ctx) {
        None => true,
        Some((prop, v)) => {
            let v = sheet.resolve(&v, path, ctx, 0);
            if prop == "flex-shrink" {
                v.trim().parse::<f64>().map_or(true, |n| n > 0.0)
            } else if v.trim() == "none" {
                false
            } else {
                let nums: Vec<f64> = split_top(&v, char::is_whitespace)
                    .iter()
                    .filter_map(|p| p.parse().ok())
                    .collect();
                nums.get(1).is_none_or(|n| *n > 0.0)
            }
        }
    }
}

/// Whether a flex container puts an item that does not fit on a line of its
/// own (it wraps, or lays its items in a column).
fn stacks(sheet: &Sheet, path: &[El], ctx: Ctx) -> bool {
    let wraps = sheet
        .value(&["flex-wrap"], path, ctx, false)
        .is_some_and(|v| v.starts_with("wrap"));
    let column = sheet
        .value(&["flex-direction"], path, ctx, false)
        .is_some_and(|v| v.starts_with("column"));
    let flow = sheet
        .value(&["flex-flow"], path, ctx, false)
        .is_some_and(|v| v.contains("wrap") || v.contains("column"));
    wraps || column || flow
}

/// The content width each page gives a call-to-action, at 360 px: the
/// viewport less the side padding and borders of every element around the
/// macro's call in the page template, and of the app frame's `main`.
/// Returns (page template, the macro call, the ancestors' path).
fn cta_hosts(macro_name: &str) -> Vec<(String, String, Vec<El>)> {
    let call = Regex::new(&format!(
        r"(?s)\{{\{{\s*\w+::{macro_name}\((.*?)\)\s*\}}\}}"
    ))
    .unwrap();
    let mut out = Vec::new();
    for (file, src) in templates() {
        if !file.starts_with("pages/") {
            continue;
        }
        let calls: Vec<String> = call.captures_iter(&src).map(|c| c[1].to_string()).collect();
        if calls.is_empty() {
            continue;
        }
        let marked = call.replace_all(&src, r#"<i data-cta="x"></i>"#);
        let doc = template_html(&marked);
        let sel = Selector::parse("i[data-cta]").unwrap();
        for (el, args) in doc.select(&sel).zip(calls) {
            let mut path: Vec<El> = path_of(el)
                .into_iter()
                .skip(1)
                .filter(|e| e.tag != "body" && e.tag != "html")
                .collect();
            path.push(El::new("main", "app-main"));
            path.extend(document_root());
            out.push((file.clone(), args, path));
        }
    }
    out
}

/// The width left for `path[0]`'s content inside the elements of `path`
/// (each one's side padding and border taken off the viewport).
fn content_px(sheet: &Sheet, path: &[El], ctx: Ctx) -> f64 {
    (0..path.len()).fold(PHONE_PX, |w, k| {
        w - sheet.sides_px(&path[k..], ctx, "padding") - sheet.sides_px(&path[k..], ctx, "border")
    })
}

/// One call-to-action molecule: its template, the classes of its row (the
/// flex line the text shares with the button), its side icon, its text
/// column and its button, and the texts it shows, as locale keys:
/// (title keys, sub keys, button keys).
struct Cta {
    file: &'static str,
    macro_name: &'static str,
    row: &'static str,
    side: &'static str,
    title: &'static str,
    sub: &'static str,
    button: &'static str,
}

/// The locale keys a call-to-action shows for `arg`: the `t(key=…)` the
/// macro call passes; else, when the call passes another value (one the
/// page computes), every key starting with `computed`; else the molecule's
/// own `default`.
fn cta_keys(args: &str, arg: &str, default: &str, computed: &str, keys: &[String]) -> Vec<String> {
    let given = Regex::new(&format!(r#"\b{arg}\s*=\s*t\(key="([^"]+)""#)).unwrap();
    if let Some(c) = given.captures(args) {
        return vec![c[1].to_string()];
    }
    if Regex::new(&format!(r"\b{arg}\s*=")).unwrap().is_match(args) {
        return keys
            .iter()
            .filter(|k| k.starts_with(computed))
            .cloned()
            .collect();
    }
    vec![default.to_string()]
}

/// F5 (AC-UX-C, bug fix-ux-audit-batch2): at 360 px, in Vietnamese and in
/// English, the near-me banner (`molecules/geo_cta`, on home, the services,
/// supplies and providers lists) and the home page's cards
/// (`molecules/provider_cta`: post a job, sign up, back to the dashboard)
/// leave their text a column wide enough for a line of two words (the
/// longest two words of the title and of the line below): the button never
/// squeezes it to one word a line or breaks a word.
///
/// Model: the row's content box is the viewport less the padding and borders
/// around it (the page's section, `main`, the banner or card itself). Unless
/// the row puts the button on a line of its own (it wraps or stacks), the
/// button takes at least its label's width on one line (it does not shrink,
/// or its label never wraps) or its longest word's (it shrinks and wraps),
/// plus its arrow, gap, padding and border, and the row's gap; the side icon
/// and its gap take their width. What is left is the most the text column can
/// get; the words' widths are lower bounds (`TEXT_EM_MIN`,
/// `TEXT_REGULAR_EM_MIN`), so a failure here is certain in any font.
#[test]
fn tc_6_a_call_to_action_text_keeps_lines_of_several_words_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let ctas = [
        Cta {
            file: "molecules/geo_cta.html",
            macro_name: "geo_cta",
            row: ".geo-cta",
            side: ".geo-cta__pin",
            title: ".geo-cta__title",
            sub: ".geo-cta__sub",
            button: ".geo-cta__btn",
        },
        Cta {
            file: "molecules/provider_cta.html",
            macro_name: "provider_cta",
            row: ".provider-cta",
            side: ".provider-cta__icon",
            title: ".provider-cta__text strong",
            sub: ".provider-cta__text span",
            button: ".btn",
        },
    ];
    // The texts each card of `provider_cta` shows (`pages/home.rs` job_cta,
    // `web::shell::provider_cta`): (title, sub, button).
    let provider_texts = [
        ("job.cta_title", "job.cta_sub", "job.cta_button"),
        (
            "provider_cta.visitor_title",
            "provider_cta.visitor_sub",
            "provider_cta.register",
        ),
        (
            "provider_cta.provider_title",
            "provider_cta.provider_sub",
            "account_menu.manage",
        ),
    ];
    let locales = [
        web::locale::Locale::vi().unwrap(),
        web::locale::Locale::en().unwrap(),
    ];
    let fill = Regex::new(r"\{\w+\}").unwrap();

    let mut checked = 0;
    let mut problems = Vec::new();
    for cta in &ctas {
        let doc = template_html(&read(&format!("templates/{}", cta.file)));
        let one = |s: &str| {
            let sel = Selector::parse(s).unwrap();
            let el = doc
                .select(&sel)
                .next()
                .unwrap_or_else(|| panic!("{}: no `{s}`", cta.file));
            path_of(el)
                .into_iter()
                .filter(|e| e.tag != "body" && e.tag != "html")
                .collect::<Vec<El>>()
        };
        // Paths inside the molecule, the row last.
        let parts = [cta.row, cta.side, cta.title, cta.sub, cta.button].map(one);
        let hosts = cta_hosts(cta.macro_name);
        assert!(!hosts.is_empty(), "no page calls {}", cta.macro_name);
        for (page, args, host) in hosts {
            let placed = |p: &Vec<El>| {
                let mut p = p.clone();
                p.extend(host.iter().cloned());
                p
            };
            let [row, side, title, sub, button] = parts.clone().map(|p| placed(&p));
            let row_w = content_px(sheet, &row, ctx);
            let shrinks = may_shrink(sheet, &button, ctx);
            let nowrap = sheet
                .value(&["white-space"], &button, ctx, true)
                .is_some_and(|v| v == "nowrap" || v == "pre");
            let side_w = sheet
                .value(&["width"], &side, ctx, false)
                .and_then(|v| length(&v, sheet.font_px(&side, ctx), sheet.root_px(ctx)))
                .unwrap_or(0.0)
                + column_gap(sheet, &side[1..], ctx);

            let texts: Vec<(String, String, String)> = if cta.macro_name == "geo_cta" {
                let keys: Vec<String> = locales[0].text_keys().map(String::from).collect();
                let titles = cta_keys(&args, "title", "geo.title", "geo.title", &keys);
                let subs = cta_keys(&args, "sub", "geo.sub", "geo.sub_", &keys);
                let buttons = cta_keys(&args, "button", "geo.button", "geo.button", &keys);
                let mut all = Vec::new();
                for t in &titles {
                    for s in &subs {
                        for b in &buttons {
                            all.push((t.clone(), s.clone(), b.clone()));
                        }
                    }
                }
                all
            } else {
                provider_texts
                    .iter()
                    .map(|(t, s, b)| (t.to_string(), s.to_string(), b.to_string()))
                    .collect()
            };

            for locale in &locales {
                for (title_key, sub_key, button_key) in &texts {
                    let say = |k: &str| fill.replace_all(&locale.text(k), "30").into_owned();
                    let label = say(button_key);
                    let btn_px = sheet.font_px(&button, ctx);
                    let btn_weight = sheet.weight(&button, ctx);
                    let label_w = if !shrinks || nowrap {
                        text_min_px(&label, btn_px, btn_weight)
                    } else {
                        label
                            .split_whitespace()
                            .map(|w| text_min_px(w, btn_px, btn_weight))
                            .fold(0.0, f64::max)
                    };
                    let button_w = label_w
                        + btn_px * ARROW_GLYPH_EM
                        + column_gap(sheet, &button, ctx)
                        + sheet.sides_px(&button, ctx, "padding")
                        + sheet.sides_px(&button, ctx, "border");
                    let beside = if stacks(sheet, &row, ctx) {
                        0.0
                    } else {
                        button_w + column_gap(sheet, &row, ctx)
                    };
                    let room = row_w - beside - side_w;
                    for (path, key) in [(&title, title_key), (&sub, sub_key)] {
                        let words = longest_two_words(&say(key));
                        let px = sheet.font_px(path, ctx);
                        let need = text_min_px(&words, px, sheet.weight(path, ctx));
                        checked += 1;
                        if need > room + 0.01 {
                            problems.push(format!(
                                "{page}, {} ({}): \"{words}\" ({key}) needs at least {need:.0} px \
                                 at {px:.1} px; the text column gets at most {room:.0} px (row \
                                 {row_w:.0} px, button \"{label}\" at least {button_w:.0} px \
                                 {}, icon and gap {side_w:.0} px)",
                                cta.file,
                                locale.lang(),
                                if beside > 0.0 {
                                    "beside it"
                                } else {
                                    "on its own line"
                                }
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 0, "no call-to-action text was checked");
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "call-to-action texts squeezed below two words a line at {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}

/// Whether a rendered element is drawn at `width` px: neither it nor an
/// ancestor is `display: none` there. For the other modules' checks of
/// rendered pages (`path_of` takes any parsed element).
pub(crate) fn drawn_at(el: ElementRef, width: f64) -> bool {
    let sheet = Sheet::get();
    let path = path_of(el);
    let ctx = Ctx::at(width);
    (0..path.len()).all(|k| {
        sheet
            .winner(&["display"], &path[k..], ctx)
            .is_none_or(|(_, v)| sheet.resolve(&v, &path[k..], ctx, 0) != "none")
    })
}

// ── Batch 3: shared pieces ──────────────────────────────────────────────────

/// The ancestors a layout gives what a page puts in `block` (the layout's
/// own elements, up to `html`).
fn block_host(layout: &str, block: &str) -> Vec<El> {
    let src = read(&format!("templates/{layout}"));
    let open = Regex::new(&format!(r"\{{%-?\s*block\s+{block}\s*-?%\}}")).unwrap();
    assert!(open.is_match(&src), "{layout} has no block `{block}`");
    let marked = open.replace(&src, r#"<i data-slot="x"></i>"#);
    let doc = template_html(&marked);
    let slot = doc
        .select(&Selector::parse("i[data-slot]").unwrap())
        .next()
        .unwrap();
    path_of(slot).into_iter().skip(1).collect()
}

/// The ancestors `page` gives the first call of `macro_name` whose
/// arguments contain `with` (the page's own elements, `body` and `html` left
/// out: a host is completed with a layout's `block_host`).
fn call_host(page: &str, macro_name: &str, with: &str) -> Vec<El> {
    let src = read(&format!("templates/{page}"));
    let call = Regex::new(&format!(
        r"(?s)\{{\{{-?\s*\w+::{macro_name}\((.*?)\)\s*-?\}}\}}"
    ))
    .unwrap();
    let m = call
        .captures_iter(&src)
        .find(|c| c[1].contains(with))
        .unwrap_or_else(|| panic!("{page} never calls {macro_name} with `{with}`"));
    let at = m.get(0).unwrap();
    let marked = format!(
        "{}<i data-slot=\"x\"></i>{}",
        &src[..at.start()],
        &src[at.end()..]
    );
    let doc = template_html(&marked);
    let slot = doc
        .select(&Selector::parse("i[data-slot]").unwrap())
        .next()
        .unwrap();
    path_of(slot)
        .into_iter()
        .skip(1)
        .filter(|e| e.tag != "body" && e.tag != "html")
        .collect()
}

/// `path` (an element and its ancestors in its own template) placed in
/// `host`: its `body` and `html` replaced by the host's ancestors.
fn placed(path: Vec<El>, host: &[El]) -> Vec<El> {
    let mut p: Vec<El> = path
        .into_iter()
        .filter(|e| e.tag != "body" && e.tag != "html")
        .collect();
    p.extend(host.iter().cloned());
    p
}

/// A template parsed for sizes: like `template_html`, and the macros that
/// draw something of a size expanded (`atoms::icon` an `<i class="fa-solid
/// …">`, `brand::logo` an `<svg class="brand-logo …">`); any other printed
/// value stands as one word of text ("T").
fn sized_html(src: &str) -> Html {
    let s = classes_plain(src);
    let logo = Regex::new(r#"\{\{-?\s*\w+::logo\(class="([^"]*)"[^}]*\}\}"#).unwrap();
    let s = logo.replace_all(&s, r#"<svg class="brand-logo $1"></svg>"#);
    let icon = Regex::new(r"\{\{-?\s*\w+::icon\(([^)]*)\)\s*-?\}\}").unwrap();
    let name = Regex::new(r#"name="([^"]*)""#).unwrap();
    let class = Regex::new(r#"class="([^"]*)""#).unwrap();
    let s = icon.replace_all(&s, |c: &Captures| {
        let n = name
            .captures(&c[1])
            .map_or("fa-x", |m| m.get(1).unwrap().as_str());
        let k = class
            .captures(&c[1])
            .map_or("", |m| m.get(1).unwrap().as_str());
        format!(r#"<i class="fa-solid {n} {k}"></i>"#)
    });
    let s = Regex::new(r"(?s)\{\{.*?\}\}").unwrap().replace_all(&s, "T");
    let s = Regex::new(r"(?s)\{%.*?%\}").unwrap().replace_all(&s, "");
    Html::parse_document(&s)
}

fn el_of(e: ElementRef) -> El {
    El {
        tag: e.value().name().to_string(),
        classes: e.value().classes().map(String::from).collect(),
    }
}

fn own_text(el: ElementRef) -> String {
    el.children()
        .filter_map(|n| n.value().as_text().map(|t| t.to_string()))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Font Awesome 6 Solid draws its widest glyphs 640 units on its 512-unit
/// em: no icon is wider than this many em.
const FA_GLYPH_EM_MAX: f64 = 1.25;

impl Sheet {
    /// A length property of the element itself, in px (`None`: not set,
    /// `auto`, a percentage).
    fn len_of(&self, prop: &str, path: &[El], ctx: Ctx) -> Option<f64> {
        let v = self.value(&[prop], path, ctx, false)?;
        length(&v, self.font_px(path, ctx), self.root_px(ctx))
    }

    fn display(&self, path: &[El], ctx: Ctx) -> String {
        self.value(&["display"], path, ctx, false)
            .unwrap_or_else(|| {
                match path[0].tag.as_str() {
                    "a" | "span" | "i" | "strong" | "em" | "small" | "label" | "code" | "b" => {
                        "inline"
                    }
                    "button" | "select" | "input" | "textarea" | "img" | "svg" => "inline-block",
                    _ => "block",
                }
                .to_string()
            })
    }

    /// The height of one line of the element's text.
    fn line_px(&self, path: &[El], ctx: Ctx) -> f64 {
        let px = self.font_px(path, ctx);
        match self.value(&["line-height"], path, ctx, true) {
            None => 1.2 * px,
            Some(v) if v == "normal" => 1.2 * px,
            Some(v) => v
                .parse::<f64>()
                .map(|n| n * px)
                .ok()
                .or_else(|| length(&v, px, self.root_px(ctx)))
                .unwrap_or_else(|| panic!("line-height `{v}` of {:?}", path[0])),
        }
    }

    /// Padding or border on the top or the bottom, from whichever of the
    /// shorthands and longhands wins.
    fn block_side_px(&self, path: &[El], ctx: Ctx, family: &str, side: &str) -> f64 {
        let (short, block, long) = if family == "padding" {
            (
                "padding".to_string(),
                "padding-block".to_string(),
                format!("padding-{side}"),
            )
        } else {
            (
                "border-width".to_string(),
                "border-block-width".to_string(),
                format!("border-{side}-width"),
            )
        };
        let border_short = format!("border-{side}");
        let mut props = vec![short.as_str(), block.as_str(), long.as_str()];
        if family == "border" {
            props.extend(["border", border_short.as_str()]);
        }
        let Some((prop, raw)) = self.winner(&props, path, ctx) else {
            return 0.0;
        };
        let v = self.resolve(&raw, path, ctx, 0);
        let parts = split_top(&v, char::is_whitespace);
        let em = self.font_px(path, ctx);
        let rem = self.root_px(ctx);
        if prop == "border" || prop == border_short {
            return parts
                .iter()
                .find_map(|p| match p.as_str() {
                    "none" | "hidden" => Some(0.0),
                    p => length(p, em, rem),
                })
                .unwrap_or(0.0);
        }
        let i = if prop == short {
            match (parts.len(), side) {
                (1 | 2, _) | (_, "top") => 0,
                _ => 2,
            }
        } else if prop == block && side == "bottom" && parts.len() > 1 {
            1
        } else {
            0
        };
        length(&parts[i], em, rem).unwrap_or_else(|| panic!("`{prop}: {v}` of {:?}", path[0]))
    }

    fn vertical_frame_px(&self, path: &[El], ctx: Ctx) -> f64 {
        ["top", "bottom"]
            .iter()
            .map(|s| {
                self.block_side_px(path, ctx, "padding", s)
                    + self.block_side_px(path, ctx, "border", s)
            })
            .sum()
    }

    fn is_flex(&self, path: &[El], ctx: Ctx) -> (bool, bool) {
        let flex = self.display(path, ctx).ends_with("flex");
        let column = self
            .value(&["flex-direction"], path, ctx, false)
            .is_some_and(|v| v.starts_with("column"));
        (flex, flex && column)
    }

    fn laid_out(&self, path: &[El], ctx: Ctx) -> bool {
        self.display(path, ctx) != "none"
            && !matches!(
                self.value(&["position"], path, ctx, false).as_deref(),
                Some("absolute" | "fixed")
            )
    }

    /// The height of the box a finger can hit: `el` at `path[0]`, its
    /// children taken from the template. An inline element's box is its
    /// line (an upper bound: a browser's is the font's content area); a box
    /// is at least its `height` and `min-height` (border-box).
    fn tap_height(&self, el: ElementRef, path: &[El], ctx: Ctx) -> f64 {
        let display = self.display(path, ctx);
        if display == "none" {
            return 0.0;
        }
        let tag = path[0].tag.as_str();
        let font = self.font_px(path, ctx);
        if tag == "svg" || tag == "img" {
            return self
                .len_of("height", path, ctx)
                .or_else(|| self.len_of("width", path, ctx))
                .unwrap_or(font);
        }
        if tag == "i" && path[0].classes.iter().any(|c| c == "fa-solid") {
            return font;
        }
        let (flex, column) = self.is_flex(path, ctx);
        let line = self.line_px(path, ctx);
        // A form control draws one line of its own; its options are a list
        // apart, not its content.
        let control = matches!(tag, "input" | "select" | "textarea");
        let texty = control || !own_text(el).is_empty();
        let mut row_max: f64 = if texty { line } else { 0.0 };
        let mut stacked = 0.0;
        for child in el
            .children()
            .filter_map(ElementRef::wrap)
            .filter(|_| !control)
        {
            let mut cp = vec![el_of(child)];
            cp.extend_from_slice(path);
            if !self.laid_out(&cp, ctx) {
                continue;
            }
            let h = self.tap_height(child, &cp, ctx);
            let inline = self.display(&cp, ctx).starts_with("inline");
            if (flex && !column) || (!flex && inline) {
                // A line in a block (not a flex) is at least its strut.
                if !flex {
                    row_max = row_max.max(line);
                }
                row_max = row_max.max(h);
            } else {
                stacked += h;
            }
        }
        let content = row_max + stacked;
        let framed = content + self.vertical_frame_px(path, ctx);
        if display == "inline" {
            return framed;
        }
        framed
            .max(self.len_of("height", path, ctx).unwrap_or(0.0))
            .max(self.len_of("min-height", path, ctx).unwrap_or(0.0))
    }

    /// The width of a box with no text of its own (an icon, a logo, an
    /// icon button), as far as the model can tell; `None` for text, whose
    /// width needs the font. A box of fixed width that a flex row may
    /// shrink (it may shrink and sets no `min-width`) counts as its content.
    fn tap_width(&self, el: ElementRef, path: &[El], ctx: Ctx) -> Option<f64> {
        let tag = path[0].tag.as_str();
        let font = self.font_px(path, ctx);
        if tag == "svg" || tag == "img" {
            return self
                .len_of("width", path, ctx)
                .or_else(|| self.len_of("height", path, ctx));
        }
        if tag == "i" && path[0].classes.iter().any(|c| c == "fa-solid") {
            return Some(font * FA_GLYPH_EM_MAX);
        }
        if !own_text(el).is_empty() {
            return None;
        }
        let frame = self.sides_px(path, ctx, "padding") + self.sides_px(path, ctx, "border");
        let kids: Vec<ElementRef> = el
            .children()
            .filter_map(ElementRef::wrap)
            .filter(|c| {
                let mut cp = vec![el_of(*c)];
                cp.extend_from_slice(path);
                self.laid_out(&cp, ctx)
            })
            .collect();
        let mut sum = 0.0;
        for c in &kids {
            let mut cp = vec![el_of(*c)];
            cp.extend_from_slice(path);
            sum += self.tap_width(*c, &cp, ctx)?;
        }
        let gap = if kids.len() > 1 {
            column_gap(self, path, ctx) * (kids.len() - 1) as f64
        } else {
            0.0
        };
        let content = sum + gap + frame;
        let min_w = self.len_of("min-width", path, ctx);
        let parent_row = path.len() > 1 && {
            let (flex, column) = self.is_flex(&path[1..], ctx);
            flex && !column
        };
        match self.len_of("width", path, ctx) {
            Some(w) if parent_row && may_shrink(self, path, ctx) && min_w.is_none() => {
                Some(w.min(content))
            }
            Some(w) => Some(w.max(min_w.unwrap_or(0.0))),
            None => Some(content.max(min_w.unwrap_or(0.0))),
        }
    }
}

// ── F8: an account email in an admin list breaks at 360 px ──────────────────

/// Stands for an email address where a template prints one.
const EMAIL_MARK: &str = "\u{a7}EMAIL\u{a7}";

/// F8 (bug fix-ux-audit-batch3): no admin page scrolls sideways at 360 px
/// for an account's email. An address has no space and may be long (the
/// server takes up to 255 characters), so an element that prints one must
/// let it break: its text wraps (`white-space` not `nowrap` / `pre`) and a
/// word may break (`overflow-wrap` / `word-wrap` `anywhere` or `break-word`,
/// or `word-break` `break-all` or `break-word`), or it cuts the address
/// itself (`overflow: hidden` with `text-overflow: ellipsis`). The admin
/// pages' templates at 360 px, in the phone-width card container the
/// admin lists turn into cards in.
#[test]
fn tc_8_an_account_email_in_an_admin_page_breaks_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx {
        viewport: PHONE_PX,
        container: Some(PHONE_PX - 32.0),
    };
    let printed = Regex::new(r"\{\{-?\s*[\w.]*email\s*-?\}\}").unwrap();
    let any = Selector::parse("body *").unwrap();
    let mut checked = 0;
    let mut problems = Vec::new();
    for (file, src) in templates() {
        if !(file.starts_with("pages/admin/") || file.starts_with("molecules/admin_")) {
            continue;
        }
        let doc = template_html(&printed.replace_all(&src, EMAIL_MARK));
        for el in doc.select(&any) {
            if !own_text(el).contains(EMAIL_MARK) {
                continue;
            }
            let path = path_of(el);
            checked += 1;
            let inherited = |p: &str| sheet.value(&[p], &path, ctx, true);
            let white_space = inherited("white-space").unwrap_or_else(|| "normal".into());
            let wraps = !["nowrap", "pre"].contains(&white_space.as_str());
            let word_breaks = ["overflow-wrap", "word-wrap"]
                .iter()
                .any(|p| inherited(p).is_some_and(|v| v == "anywhere" || v == "break-word"))
                || inherited("word-break").is_some_and(|v| v == "break-all" || v == "break-word");
            let own = |p: &str| sheet.value(&[p], &path, ctx, false);
            let clipped = own("text-overflow").is_some_and(|v| v == "ellipsis")
                && own("overflow").is_some_and(|v| v == "hidden" || v == "clip");
            if !((wraps && word_breaks) || clipped) {
                problems.push(format!(
                    "{}: white-space {white_space}, a word {} break, not cut with an ellipsis",
                    describe(&file, &path),
                    if word_breaks { "may" } else { "may not" }
                ));
            }
        }
    }
    assert!(checked > 0, "no admin template prints an email");
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "an account email that cannot break, so a long one scrolls the page sideways at \
         {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}

// ── F9: an offer row's name keeps lines of several words at 360 px ──────────

/// The demo catalogue (`infrastructure/src/demo/data.json`), which the
/// demo pages and the audit are made of.
fn demo_data() -> serde_json::Value {
    let path = web_dir()
        .parent()
        .unwrap()
        .join("infrastructure/src/demo/data.json");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&src).unwrap()
}

fn demo_strings(data: &serde_json::Value, list: &str, field: &str) -> Vec<String> {
    data[list]
        .as_array()
        .unwrap_or_else(|| panic!("data.json has no `{list}`"))
        .iter()
        .filter_map(|r| r[field].as_str().map(String::from))
        .collect()
}

/// Font Awesome 6 Solid draws `fa-chevron-right` 320 units wide on its
/// 512-unit em.
const CHEVRON_RIGHT_GLYPH_EM: f64 = 0.625;

/// F9 (bug fix-ux-audit-batch3): on a service's and a supply's page at
/// 360 px, a row of "the provider's other services" (`molecules/offer_rows`
/// in `organisms/provider_offers`) leaves the service's name a column wide
/// enough for its two longest words side by side, for every demo service
/// with its own price note. Model: the row's content box (the page, the
/// card, the link's padding taken off); the icon, the chevron and the gaps
/// between the four take their widths; a price that never wraps takes its
/// whole text, one that wraps its longest word. Text widths are lower
/// bounds (`TEXT_EM_MIN`, `TEXT_REGULAR_EM_MIN`), so a failure is certain.
#[test]
fn tc_9_an_offer_row_name_keeps_lines_of_several_words_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let data = demo_data();
    let services: Vec<(String, String)> = data["services"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| {
            let note = s["price_note"].as_str()?;
            Some((s["name"].as_str()?.to_string(), note.to_string()))
        })
        .collect();
    assert!(!services.is_empty(), "no demo service has a price note");

    let app = block_host("layouts/app.html", "main");
    let card = placed(vec![El::new("section", "detail-card")], &[]);
    let doc = sized_html(&read("templates/molecules/offer_rows.html"));
    let one = |s: &str| {
        let sel = Selector::parse(s).unwrap();
        doc.select(&sel)
            .next()
            .unwrap_or_else(|| panic!("molecules/offer_rows.html: no `{s}`"))
    };
    let mut problems = Vec::new();
    for page in ["pages/service.html", "pages/product.html"] {
        let mut host = card.clone();
        host.extend(call_host(page, "provider_offers", ""));
        host.extend(app.iter().cloned());
        let at = |s: &str| placed(path_of(one(s)), &host);
        let link = at(".offer-rows__link");
        let icon = at(".offer-rows__icon");
        let name = at(".offer-rows__name");
        let price = at(".offer-rows__price");
        let chevron = at(".offer-rows__chevron");

        let row_w = content_px(sheet, &link, ctx);
        let icon_w = sheet.len_of("width", &icon, ctx).unwrap_or(0.0);
        let chevron_w = sheet.font_px(&chevron, ctx) * CHEVRON_RIGHT_GLYPH_EM;
        let gaps = 3.0 * column_gap(sheet, &link, ctx);
        let price_px = sheet.font_px(&price, ctx);
        let price_weight = sheet.weight(&price, ctx);
        let price_nowrap = sheet
            .value(&["white-space"], &price, ctx, true)
            .is_some_and(|v| v == "nowrap" || v == "pre");
        let name_px = sheet.font_px(&name, ctx);
        let name_weight = sheet.weight(&name, ctx);
        for (service, note) in &services {
            let price_w = if price_nowrap || !may_shrink(sheet, &price, ctx) {
                text_min_px(note, price_px, price_weight)
            } else {
                note.split_whitespace()
                    .map(|w| text_min_px(w, price_px, price_weight))
                    .fold(0.0, f64::max)
            };
            let room = row_w - icon_w - chevron_w - gaps - price_w;
            let words = longest_two_words(service);
            let need = text_min_px(&words, name_px, name_weight);
            if need > room + 0.01 {
                problems.push(format!(
                    "{page}: \"{service}\": \"{words}\" needs at least {need:.0} px; the name \
                     gets at most {room:.0} px (row {row_w:.0} px, icon {icon_w:.0}, chevron \
                     {chevron_w:.0}, gaps {gaps:.0}, price \"{note}\" at least {price_w:.0} px{})",
                    if price_nowrap { ", never wrapping" } else { "" }
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "offer row names squeezed below two words a line at {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}

// ── F10: the controls a finger taps are at least 44 px ──────────────────────

/// The least a tap target measures in its smaller dimension (web
/// CLAUDE.md, "Large tap targets (min 44 px)").
const TAP_MIN_PX: f64 = 44.0;

/// One control the audit measured under 44 px: where it is drawn and the
/// ancestors its page gives it.
struct TapTarget {
    what: &'static str,
    file: &'static str,
    selector: &'static str,
    host: Vec<El>,
}

/// F10 (bug fix-ux-audit-batch3): at 360 px each control below is at least
/// 44 px in its smaller dimension. Visitor: the top bar's brand link, the
/// sign-in page's "forgot password" link (alone on its line, not a link in
/// a sentence), the provider page's rating link, the article page's
/// breadcrumb links. Admin: the result bar's sort select, the header's
/// logo link, the Markdown editor's mode buttons, a sheet's close button.
///
/// Model (`Sheet::tap_height`, `Sheet::tap_width`): the box's border-box
/// height (at least `height` and `min-height`; its content is its text's
/// line, or its children laid out in a row or stacked; an inline link's
/// box is its line, more than a browser gives it); its width only where no
/// text sets it (a logo, an icon button), a fixed width that a flex row may
/// shrink counted as its content. Not here, and why: the listing search
/// box (its 48 px pill is the `<label>` around the input, so a tap anywhere
/// on it focuses the input), the footer links (`min-height: 44px`), the
/// cards' title links and the admin rows' title links (the photo, the
/// details button, the row's open button go to the same page and are
/// 44 px or more).
#[test]
fn tc_10_the_listed_controls_are_at_least_44px_to_tap_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let app = block_host("layouts/app.html", "main");
    let auth = block_host("layouts/auth.html", "card");
    let admin = block_host("layouts/admin.html", "content");
    let mut rating_host = call_host("pages/provider.html", "rating_line", "href=");
    rating_host.extend(app.iter().cloned());
    let targets = [
        TapTarget {
            what: "top bar: the brand link",
            file: "organisms/app_nav.html",
            selector: "a.app-nav__brand",
            host: Vec::new(),
        },
        TapTarget {
            what: "sign-in page: the forgot-password link",
            file: "pages/login.html",
            selector: "form.auth-form p > a",
            host: auth,
        },
        TapTarget {
            what: "provider page: the rating link",
            file: "molecules/rating_line.html",
            selector: "a.rating-line",
            host: rating_host,
        },
        TapTarget {
            what: "article page: a breadcrumb link",
            file: "pages/article.html",
            selector: ".crumbs a",
            host: app,
        },
        TapTarget {
            what: "admin result bar: the sort select",
            file: "molecules/admin_search.html",
            selector: "select#admin-sort",
            host: admin.clone(),
        },
        TapTarget {
            what: "admin header: the logo link",
            file: "layouts/admin.html",
            selector: "a.ash-logo",
            host: Vec::new(),
        },
        TapTarget {
            what: "Markdown editor: a mode button",
            file: "organisms/markdown_editor.html",
            selector: "button.md-editor__mode",
            host: admin.clone(),
        },
        TapTarget {
            what: "a sheet's close button",
            file: "molecules/sheet_header.html",
            selector: "button.contact-sheet__close",
            host: admin,
        },
    ];
    let measure = |t: &TapTarget| {
        let doc = sized_html(&read(&format!("templates/{}", t.file)));
        let sel = Selector::parse(t.selector).unwrap();
        let el = doc
            .select(&sel)
            .next()
            .unwrap_or_else(|| panic!("{}: no `{}`", t.file, t.selector));
        let path = if t.host.is_empty() {
            path_of(el)
        } else {
            placed(path_of(el), &t.host)
        };
        (
            sheet.tap_width(el, &path, ctx),
            sheet.tap_height(el, &path, ctx),
        )
    };
    let smaller = |(w, h): (Option<f64>, f64)| h.min(w.unwrap_or(f64::INFINITY));

    // The model passes controls already 44 px or more (two of those left
    // out above among them), so a failure below is the control's own.
    let good = [
        ("organisms/app_footer.html", "ul.app-footer__links a"),
        ("molecules/search_bar.html", "label.list-search__input"),
        ("organisms/app_nav.html", "a.app-nav__icon-btn"),
        ("organisms/provider_card.html", "a.btn.btn-outline-success"),
    ];
    for (file, selector) in good {
        let t = TapTarget {
            what: "",
            file,
            selector,
            host: Vec::new(),
        };
        let size = measure(&t);
        assert!(
            smaller(size) >= TAP_MIN_PX,
            "the model measures {file} `{selector}` at {size:?}, under {TAP_MIN_PX} px"
        );
    }

    let mut problems = Vec::new();
    for t in &targets {
        let (w, h) = measure(t);
        if smaller((w, h)) < TAP_MIN_PX - 0.01 {
            problems.push(format!(
                "{} ({}, `{}`): {} × {h:.1} px",
                t.what,
                t.file,
                t.selector,
                w.map_or("text-wide".to_string(), |w| format!("{w:.1}"))
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "tap targets under {TAP_MIN_PX} px at {PHONE_PX} px (width × height):\n{}",
        problems.join("\n")
    );
}

// ── F11: muted and outline-button text reads at 4.5:1 ───────────────────────

/// The colour drawn behind `path[0]`: the nearest ancestor-or-self
/// background colour, a translucent one blended over what is under it,
/// white under the page. `None` when a gradient or an image is the
/// background (the model cannot tell its colour).
fn background_of(sheet: &Sheet, path: &[El], ctx: Ctx) -> Option<Rgba> {
    for k in 0..path.len() {
        let Some((_, raw)) = sheet.winner(&["background-color", "background"], &path[k..], ctx)
        else {
            continue;
        };
        let v = sheet.resolve(&raw, &path[k..], ctx, 0).to_lowercase();
        if v.contains("gradient(") || v.contains("url(") {
            return None;
        }
        let Some(c) = split_top(&v, char::is_whitespace)
            .iter()
            .find_map(|t| parse_color(t))
        else {
            continue;
        };
        if c[3] <= 0.0 {
            continue;
        }
        if c[3] >= 1.0 {
            return Some(c);
        }
        let under = background_of(sheet, &path[k + 1..], ctx)?;
        let a = c[3];
        return Some([
            a * c[0] + (1.0 - a) * under[0],
            a * c[1] + (1.0 - a) * under[1],
            a * c[2] + (1.0 - a) * under[2],
            1.0,
        ]);
    }
    Some(white())
}

/// The text colour of `path[0]`, `None` when the model cannot read it.
fn text_color(sheet: &Sheet, path: &[El], ctx: Ctx) -> Option<Rgba> {
    match sheet.value(&["color"], path, ctx, false) {
        Some(v) if v.eq_ignore_ascii_case("currentcolor") || v == "inherit" => {
            text_color(sheet, path.get(1..).filter(|p| !p.is_empty())?, ctx)
        }
        Some(v) => parse_color(&v),
        None if path.len() > 1 => text_color(sheet, &path[1..], ctx),
        None => Some([0.0, 0.0, 0.0, 1.0]),
    }
}

/// The outline buttons F11 found under 4.5:1.
const F11_OUTLINES: [&str; 3] = [
    "btn-outline-secondary",
    "btn-outline-success",
    "btn-outline-danger",
];

/// F11: a rendered element with text of its own, drawn at `width`, in the
/// muted colour (`--muted`) or inside an outline button of `F11_OUTLINES`,
/// read against the background it sits on (`background_of`): a description
/// of it when it is under 4.5:1 (normal text) or 3:1 (large text).
pub(crate) fn muted_or_outline_contrast(el: ElementRef, width: f64) -> Option<String> {
    let text = own_text(el);
    if text.is_empty() {
        return None;
    }
    let sheet = Sheet::get();
    let ctx = Ctx::at(width);
    let path = path_of(el);
    if path
        .iter()
        .any(|e| e.classes.iter().any(|c| c == "visually-hidden"))
    {
        return None;
    }
    let muted = parse_color(&sheet.resolve("var(--muted)", &document_root(), ctx, 0))?;
    let fg = text_color(sheet, &path, ctx)?;
    let is_muted = (0..3).all(|i| (fg[i] - muted[i]).abs() < 0.5) && fg[3] >= 1.0;
    let outline = path
        .iter()
        .flat_map(|e| e.classes.iter())
        .find(|c| F11_OUTLINES.contains(&c.as_str()));
    if (!is_muted && outline.is_none()) || !drawn_at(el, width) {
        return None;
    }
    let bg = background_of(sheet, &path, ctx)?;
    let px = sheet.font_px(&path, ctx);
    let weight = sheet.weight(&path, ctx);
    let large = px >= LARGE_PX || (px >= LARGE_BOLD_PX && weight >= 700.0);
    let need = if large {
        CONTRAST_LARGE
    } else {
        CONTRAST_NORMAL
    };
    let ratio = contrast(fg, bg);
    let short: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = short.chars().take(40).collect();
    (ratio < need).then(|| {
        format!(
            "<{} class=\"{}\"> \"{short}\"{}: rgb({:.0}, {:.0}, {:.0}) on rgb({:.0}, {:.0}, \
             {:.0}) at {px:.1} px is {ratio:.2}:1, needs {need}:1",
            path[0].tag,
            path[0].classes.join(" "),
            outline.map_or(String::new(), |c| format!(" in a {c}")),
            fg[0],
            fg[1],
            fg[2],
            bg[0],
            bg[1],
            bg[2]
        )
    })
}

// ── F12: field limits come from `limits`, the server cuts at the same one ───

/// F12 (bug fix-ux-audit-batch3, AC-UX-A-02): no template writes a field's
/// `maxlength` or `minlength` as a number (they come from `limits`, the
/// server's constants), and the admin toolbar's text filter (today the
/// providers' address filter, `area`) is cut by the server
/// (`ListPosition::area`, `web/src/pages/admin/mod.rs`) at the very
/// constant its box's `maxlength` names, never a number of its own.
#[test]
fn tc_12_field_limits_come_from_limits_and_match_the_server_cut() {
    // An attribute written as a number, or a number passed to a macro's
    // limit argument (`maxlength=`, `minlength=`, `…_max=`, `…_min=`; 0 is
    // a macro's "no limit" default).
    let attr = Regex::new(r#"\b(maxlength|minlength)="\s*(\d+)\s*""#).unwrap();
    let arg = Regex::new(r"\b(maxlength|minlength|\w+_max|\w+_min)\s*=\s*(\d+)\b").unwrap();
    let mut problems = Vec::new();
    for (file, src) in templates() {
        for (n, line) in src.lines().enumerate() {
            let numbers = attr
                .captures_iter(line)
                .chain(arg.captures_iter(line).filter(|c| &c[2] != "0"));
            for c in numbers {
                problems.push(format!(
                    "templates/{file}:{}: {} is the number {}, not a `limits` value",
                    n + 1,
                    &c[1],
                    &c[2]
                ));
            }
        }
    }

    // The toolbar's text filter and the server's cut of it.
    let toolbar = read("templates/molecules/admin_search.html");
    let field = Regex::new(r#"(?s)<input[^>]*id="admin-text-[^>]*>"#).unwrap();
    let input = field
        .find(&toolbar)
        .expect("molecules/admin_search.html: the toolbar text filter")
        .as_str();
    let named = Regex::new(r#"maxlength="\{\{\s*limits\.(\w+)\s*\}\}""#).unwrap();
    let constant = named.captures(input).map(|c| {
        let key = c[1].to_string();
        let views = read("src/views.rs");
        let maps = Regex::new(&format!(r"\b{key}:\s*([A-Z_][A-Z0-9_]*)\s*,")).unwrap();
        maps.captures(&views)
            .unwrap_or_else(|| panic!("FIELD_LIMITS has no `{key}`"))[1]
            .to_string()
    });
    let admin = read("src/pages/admin/mod.rs");
    let start = admin
        .find("pub fn area(&self)")
        .expect("ListPosition::area in web/src/pages/admin/mod.rs");
    let body = &admin[start..];
    let body = &body[..body.find("\n    }\n").unwrap()];
    let numbers: Vec<&str> = Regex::new(r"\b\d{2,}\b")
        .unwrap()
        .find_iter(body)
        .map(|m| m.as_str())
        .collect();
    if !numbers.is_empty() {
        problems.push(format!(
            "ListPosition::area cuts at a number of its own ({}), not a named constant",
            numbers.join(", ")
        ));
    }
    match &constant {
        Some(c) if !body.contains(c.as_str()) => problems.push(format!(
            "the toolbar text filter's maxlength is `{c}` but ListPosition::area does not cut \
             at it"
        )),
        Some(_) => {}
        None => problems.push(
            "the toolbar text filter's maxlength names no `limits` value, so the server's cut \
             cannot be the same constant"
                .to_string(),
        ),
    }
    assert!(
        problems.is_empty(),
        "field limits not from the one constant:\n{}",
        problems.join("\n")
    );
}

// ── F13: names read whole at 360 px ─────────────────────────────────────────

/// Be Vietnam Pro's advance widths, in em, at weights 600 and 700: the
/// printable ASCII the names use and every Vietnamese letter. Read from the
/// `hmtx` and `cmap` tables of `static/fonts/be-vietnam-pro/
/// be-vietnam-pro-{600,700}-{latin,vietnamese}.woff2` (no font parser in
/// the workspace). Kerning is left out (a few tenths of a pixel a pair).
const BE_VIETNAM_PRO_EM: &[(char, f64, f64)] = &[
    (' ', 0.230, 0.230),
    ('!', 0.320, 0.341),
    ('\"', 0.367, 0.391),
    ('%', 0.863, 0.871),
    ('&', 0.755, 0.763),
    ('\x27', 0.208, 0.222),
    ('(', 0.449, 0.453),
    (')', 0.449, 0.453),
    ('+', 0.637, 0.652),
    (',', 0.332, 0.346),
    ('-', 0.607, 0.607),
    ('.', 0.319, 0.335),
    ('/', 0.528, 0.541),
    ('0', 0.692, 0.700),
    ('1', 0.415, 0.431),
    ('2', 0.660, 0.664),
    ('3', 0.674, 0.680),
    ('4', 0.716, 0.720),
    ('5', 0.674, 0.682),
    ('6', 0.693, 0.700),
    ('7', 0.596, 0.598),
    ('8', 0.656, 0.668),
    ('9', 0.693, 0.700),
    (':', 0.319, 0.335),
    (';', 0.332, 0.346),
    ('?', 0.605, 0.621),
    ('A', 0.758, 0.769),
    ('B', 0.698, 0.709),
    ('C', 0.778, 0.780),
    ('D', 0.743, 0.751),
    ('E', 0.634, 0.642),
    ('F', 0.640, 0.644),
    ('G', 0.788, 0.790),
    ('H', 0.725, 0.732),
    ('I', 0.280, 0.290),
    ('J', 0.482, 0.491),
    ('K', 0.703, 0.716),
    ('L', 0.637, 0.643),
    ('M', 0.877, 0.888),
    ('N', 0.743, 0.749),
    ('O', 0.828, 0.828),
    ('P', 0.667, 0.679),
    ('Q', 0.825, 0.826),
    ('R', 0.697, 0.712),
    ('S', 0.656, 0.666),
    ('T', 0.674, 0.686),
    ('U', 0.733, 0.738),
    ('V', 0.732, 0.745),
    ('W', 1.039, 1.057),
    ('X', 0.753, 0.769),
    ('Y', 0.701, 0.718),
    ('Z', 0.664, 0.667),
    ('a', 0.652, 0.658),
    ('b', 0.662, 0.668),
    ('c', 0.624, 0.629),
    ('d', 0.662, 0.668),
    ('e', 0.611, 0.618),
    ('f', 0.401, 0.409),
    ('g', 0.654, 0.659),
    ('h', 0.600, 0.608),
    ('i', 0.285, 0.296),
    ('j', 0.292, 0.301),
    ('k', 0.584, 0.599),
    ('l', 0.277, 0.288),
    ('m', 0.895, 0.896),
    ('n', 0.590, 0.598),
    ('o', 0.652, 0.658),
    ('p', 0.662, 0.668),
    ('q', 0.662, 0.668),
    ('r', 0.416, 0.429),
    ('s', 0.527, 0.537),
    ('t', 0.434, 0.438),
    ('u', 0.581, 0.588),
    ('v', 0.588, 0.594),
    ('w', 0.879, 0.884),
    ('x', 0.591, 0.608),
    ('y', 0.592, 0.597),
    ('z', 0.514, 0.521),
    ('à', 0.660, 0.663),
    ('á', 0.660, 0.663),
    ('ả', 0.660, 0.663),
    ('ã', 0.660, 0.663),
    ('ạ', 0.660, 0.663),
    ('ă', 0.660, 0.663),
    ('ằ', 0.660, 0.663),
    ('ắ', 0.660, 0.663),
    ('ẳ', 0.660, 0.663),
    ('ẵ', 0.660, 0.663),
    ('ặ', 0.660, 0.663),
    ('â', 0.660, 0.663),
    ('ầ', 0.660, 0.663),
    ('ấ', 0.660, 0.663),
    ('ẩ', 0.660, 0.663),
    ('ẫ', 0.660, 0.663),
    ('ậ', 0.660, 0.663),
    ('è', 0.615, 0.618),
    ('é', 0.615, 0.618),
    ('ẻ', 0.615, 0.618),
    ('ẽ', 0.615, 0.618),
    ('ẹ', 0.615, 0.618),
    ('ê', 0.615, 0.618),
    ('ề', 0.615, 0.618),
    ('ế', 0.615, 0.618),
    ('ể', 0.615, 0.618),
    ('ễ', 0.615, 0.618),
    ('ệ', 0.615, 0.618),
    ('ì', 0.294, 0.302),
    ('í', 0.294, 0.302),
    ('ỉ', 0.294, 0.302),
    ('ĩ', 0.294, 0.302),
    ('ị', 0.294, 0.302),
    ('ò', 0.656, 0.658),
    ('ó', 0.656, 0.658),
    ('ỏ', 0.656, 0.658),
    ('õ', 0.656, 0.658),
    ('ọ', 0.656, 0.658),
    ('ô', 0.656, 0.658),
    ('ồ', 0.656, 0.658),
    ('ố', 0.656, 0.658),
    ('ổ', 0.656, 0.658),
    ('ỗ', 0.656, 0.658),
    ('ộ', 0.656, 0.658),
    ('ơ', 0.660, 0.669),
    ('ờ', 0.656, 0.658),
    ('ớ', 0.656, 0.658),
    ('ở', 0.656, 0.658),
    ('ỡ', 0.651, 0.651),
    ('ợ', 0.656, 0.658),
    ('ù', 0.598, 0.601),
    ('ú', 0.598, 0.601),
    ('ủ', 0.598, 0.601),
    ('ũ', 0.598, 0.601),
    ('ụ', 0.598, 0.601),
    ('ư', 0.587, 0.592),
    ('ừ', 0.598, 0.601),
    ('ứ', 0.598, 0.601),
    ('ử', 0.598, 0.601),
    ('ữ', 0.598, 0.601),
    ('ự', 0.598, 0.601),
    ('ỳ', 0.592, 0.597),
    ('ý', 0.592, 0.597),
    ('ỷ', 0.592, 0.597),
    ('ỹ', 0.592, 0.597),
    ('ỵ', 0.592, 0.597),
    ('đ', 0.677, 0.684),
    ('À', 0.758, 0.769),
    ('Á', 0.758, 0.769),
    ('Ả', 0.758, 0.769),
    ('Ã', 0.758, 0.769),
    ('Ạ', 0.758, 0.769),
    ('Ă', 0.758, 0.769),
    ('Ằ', 0.758, 0.769),
    ('Ắ', 0.758, 0.769),
    ('Ẳ', 0.758, 0.769),
    ('Ẵ', 0.758, 0.769),
    ('Ặ', 0.758, 0.769),
    ('Â', 0.758, 0.769),
    ('Ầ', 0.758, 0.769),
    ('Ấ', 0.758, 0.769),
    ('Ẩ', 0.758, 0.769),
    ('Ẫ', 0.758, 0.769),
    ('Ậ', 0.758, 0.769),
    ('È', 0.640, 0.646),
    ('É', 0.640, 0.646),
    ('Ẻ', 0.640, 0.646),
    ('Ẽ', 0.640, 0.646),
    ('Ẹ', 0.640, 0.646),
    ('Ê', 0.640, 0.646),
    ('Ề', 0.640, 0.646),
    ('Ế', 0.640, 0.646),
    ('Ể', 0.640, 0.646),
    ('Ễ', 0.640, 0.646),
    ('Ệ', 0.640, 0.646),
    ('Ì', 0.292, 0.298),
    ('Í', 0.292, 0.298),
    ('Ỉ', 0.292, 0.298),
    ('Ĩ', 0.292, 0.298),
    ('Ị', 0.292, 0.298),
    ('Ò', 0.828, 0.828),
    ('Ó', 0.828, 0.828),
    ('Ỏ', 0.828, 0.828),
    ('Õ', 0.828, 0.828),
    ('Ọ', 0.828, 0.828),
    ('Ô', 0.828, 0.828),
    ('Ồ', 0.828, 0.828),
    ('Ố', 0.828, 0.828),
    ('Ổ', 0.828, 0.828),
    ('Ỗ', 0.828, 0.828),
    ('Ộ', 0.828, 0.828),
    ('Ơ', 0.828, 0.828),
    ('Ờ', 0.828, 0.828),
    ('Ớ', 0.828, 0.828),
    ('Ở', 0.828, 0.828),
    ('Ỡ', 0.828, 0.828),
    ('Ợ', 0.828, 0.828),
    ('Ù', 0.745, 0.746),
    ('Ú', 0.745, 0.746),
    ('Ủ', 0.745, 0.746),
    ('Ũ', 0.745, 0.746),
    ('Ụ', 0.745, 0.746),
    ('Ư', 0.745, 0.746),
    ('Ừ', 0.745, 0.746),
    ('Ứ', 0.745, 0.746),
    ('Ử', 0.745, 0.746),
    ('Ữ', 0.745, 0.746),
    ('Ự', 0.745, 0.746),
    ('Ỳ', 0.701, 0.718),
    ('Ý', 0.701, 0.718),
    ('Ỷ', 0.701, 0.718),
    ('Ỹ', 0.701, 0.718),
    ('Ỵ', 0.701, 0.718),
    ('Đ', 0.786, 0.784),
];

/// A text's width in Be Vietnam Pro at `px` and `weight` (600 or bolder
/// reads the 700 column only from 700), with `spacing` after each
/// character; a character not in the table counts as the lower bound of
/// any sans-serif (`TEXT_REGULAR_EM_MIN`), so the width never overstates.
fn be_vietnam_px(text: &str, px: f64, weight: f64, spacing: f64) -> f64 {
    text.chars()
        .map(|c| {
            let em = BE_VIETNAM_PRO_EM.iter().find(|(k, _, _)| *k == c).map_or(
                TEXT_REGULAR_EM_MIN,
                |(_, w600, w700)| {
                    if weight >= 700.0 {
                        *w700
                    } else {
                        *w600
                    }
                },
            );
            em * px + spacing
        })
        .sum()
}

/// How many lines `text` takes in a box `width` wide, words wrapped
/// greedily, a word wider than the box broken over lines.
fn lines_needed(text: &str, width: f64, px: f64, weight: f64) -> usize {
    let space = be_vietnam_px(" ", px, weight, 0.0);
    let mut lines = 1;
    let mut cur: f64 = 0.0;
    for word in text.split_whitespace() {
        let w = be_vietnam_px(word, px, weight, 0.0);
        let add = if cur == 0.0 { w } else { space + w };
        if cur > 0.0 && cur + add > width {
            lines += 1;
            cur = 0.0;
        }
        if w > width {
            let pieces = (w / width).ceil() as usize;
            lines += pieces - 1;
            cur = w - (pieces - 1) as f64 * width;
        } else {
            cur += if cur == 0.0 { w } else { space + w };
        }
    }
    lines
}

/// F13 (bug fix-ux-audit-batch3): on the home page at 360 px, every demo
/// category name (the service and supply types of the demo catalogue) fits
/// the lines its tile shows (`-webkit-line-clamp` on `.cat-item__label`),
/// so none is cut with an ellipsis. Model: the home row (`folding_grid`) is
/// a grid of equal columns in the page's content box; a tile is its cell (at
/// most its `max-width`) less its padding; the name is set in Be Vietnam Pro
/// at the label's size and weight (`BE_VIETNAM_PRO_EM`).
#[test]
fn tc_13_every_demo_category_name_fits_its_home_tile_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let data = demo_data();
    let mut names = demo_strings(&data, "service_types", "name");
    names.extend(demo_strings(&data, "supply_types", "name"));
    assert!(!names.is_empty(), "no demo category");

    let mut host = call_host("pages/home.html", "folding_grid", "");
    host.extend(block_host("layouts/app.html", "main"));
    let grid = placed(vec![El::new("ul", "cat-grid cat-strip")], &host);
    let mut cell = vec![El::new("li", "cat-grid__item--service cat-fold--shown")];
    cell.extend(grid.clone());
    let mut tile = vec![El::new("a", "cat-item")];
    tile.extend(cell);
    let mut label = vec![El::new("span", "cat-item__label")];
    label.extend(tile.clone());

    let columns = sheet
        .value(&["grid-template-columns"], &grid, ctx, false)
        .and_then(|v| {
            Regex::new(r"repeat\(\s*(\d+)\s*,")
                .unwrap()
                .captures(&v)
                .map(|c| c[1].parse::<f64>().unwrap())
        })
        .expect("the home row's grid columns at 360 px");
    let gap = column_gap(sheet, &grid, ctx);
    let row_w = content_px(sheet, &grid, ctx);
    let cell_w = (row_w - gap * (columns - 1.0)) / columns;
    let tile_w = sheet
        .len_of("max-width", &tile, ctx)
        .map_or(cell_w, |m| m.min(cell_w));
    let label_w = tile_w
        - sheet.sides_px(&tile, ctx, "padding")
        - sheet.sides_px(&tile, ctx, "border")
        - sheet.sides_px(&label, ctx, "padding");
    let clamp = sheet
        .value(&["-webkit-line-clamp"], &label, ctx, false)
        .and_then(|v| v.parse::<usize>().ok());
    let px = sheet.font_px(&label, ctx);
    let weight = sheet.weight(&label, ctx);

    let mut problems = Vec::new();
    if let Some(max_lines) = clamp {
        for name in &names {
            let lines = lines_needed(name, label_w, px, weight);
            if lines > max_lines {
                problems.push(format!(
                    "\"{name}\" takes {lines} lines in a {label_w:.1} px label at {px:.2} px \
                     weight {weight:.0}; the tile shows {max_lines}"
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "category names cut on the home tiles at {PHONE_PX} px ({columns} columns of \
         {cell_w:.1} px):\n{}",
        problems.join("\n")
    );
}

/// The documented default site name (`SITE_NAME` in `backend/.env.example`).
fn default_site_name() -> String {
    let path = web_dir()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(".env.example");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    src.lines()
        .find_map(|l| l.strip_prefix("SITE_NAME="))
        .expect("SITE_NAME in .env.example")
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Font Awesome 6 Solid draws `fa-language` 640 units wide and
/// `fa-chevron-down` 512 on its 512-unit em.
const LANGUAGE_GLYPH_EM: f64 = 1.25;
const CHEVRON_DOWN_GLYPH_EM: f64 = 1.0;

/// F13 (bug fix-ux-audit-batch3): at 360 px, in Vietnamese and in English,
/// a visitor's top bar shows the default site name (`SITE_NAME` of
/// `.env.example`) whole. Model (`organisms/app_nav.html`, signed out):
/// the bar's content box holds the brand (logo, gap, name) and the actions
/// (search button, language switch with the current code, sign-in button,
/// their gaps), which never shrink; the name is set in Be Vietnam Pro at
/// its size, weight and letter spacing (`BE_VIETNAM_PRO_EM`), the
/// language code likewise, the icons at their glyph widths.
#[test]
fn tc_14_the_default_site_name_fits_the_top_bar_at_360px() {
    let sheet = Sheet::get();
    let ctx = Ctx::at(PHONE_PX);
    let site_name = default_site_name();
    let nav = sized_html(&read("templates/organisms/app_nav.html"));
    let find = |doc: &Html, s: &str| {
        let sel = Selector::parse(s).unwrap();
        let el = doc
            .select(&sel)
            .next()
            .unwrap_or_else(|| panic!("no `{s}`"));
        path_of(el)
    };
    let bar = find(&nav, "nav.app-nav");
    let brand = find(&nav, "a.app-nav__brand");
    let logo = find(&nav, "svg.app-nav__logo");
    let name = find(&nav, "span.app-nav__name");
    let actions = find(&nav, "div.app-nav__actions");
    let search = find(&nav, "a.app-nav__icon-btn");
    let login = find(&nav, "a.app-nav__login");

    let lang_doc = sized_html(&read("templates/molecules/language_switch.html"));
    let in_actions = |p: Vec<El>| placed(p, &actions);
    let lang_btn = in_actions(find(&lang_doc, "summary.lang-menu__btn"));
    let lang_code = in_actions(find(&lang_doc, "span.lang-menu__code"));
    let lang_chevron = in_actions(find(&lang_doc, "i.lang-menu__chevron"));

    let width = |p: &[El]| {
        sheet
            .len_of("width", p, ctx)
            .unwrap_or_else(|| panic!("no width for {:?} at {PHONE_PX} px", p[0]))
    };
    let spacing = |p: &[El]| {
        sheet
            .value(&["letter-spacing"], p, ctx, true)
            .and_then(|v| length(&v, sheet.font_px(p, ctx), sheet.root_px(ctx)))
            .unwrap_or(0.0)
    };
    let bar_w =
        PHONE_PX - sheet.sides_px(&bar, ctx, "padding") - sheet.sides_px(&bar, ctx, "border");

    let mut problems = Vec::new();
    for code in ["vi", "en"] {
        let code_text = code.to_uppercase();
        let code_px = sheet.font_px(&lang_code, ctx);
        let code_w = be_vietnam_px(
            &code_text,
            code_px,
            sheet.weight(&lang_code, ctx),
            spacing(&lang_code),
        );
        let btn_px = sheet.font_px(&lang_btn, ctx);
        let chevron_shown = sheet.display(&lang_chevron, ctx) != "none";
        let items = if chevron_shown { 3.0 } else { 2.0 };
        let mut lang_w = sheet.sides_px(&lang_btn, ctx, "padding")
            + sheet.sides_px(&lang_btn, ctx, "border")
            + btn_px * LANGUAGE_GLYPH_EM
            + code_w
            + column_gap(sheet, &lang_btn, ctx) * (items - 1.0);
        if chevron_shown {
            lang_w += sheet.font_px(&lang_chevron, ctx) * CHEVRON_DOWN_GLYPH_EM;
        }
        lang_w = lang_w.max(sheet.len_of("min-width", &lang_btn, ctx).unwrap_or(0.0));
        let actions_w =
            width(&search) + lang_w + width(&login) + 2.0 * column_gap(sheet, &actions, ctx);
        let room = bar_w - actions_w - width(&logo) - column_gap(sheet, &brand, ctx);
        let name_w = be_vietnam_px(
            &site_name,
            sheet.font_px(&name, ctx),
            sheet.weight(&name, ctx),
            spacing(&name),
        );
        if name_w > room + 0.01 {
            problems.push(format!(
                "{code}: \"{site_name}\" is {name_w:.1} px; the bar leaves it {room:.1} px \
                 (content {bar_w:.0} px, actions {actions_w:.1} px with the \"{code_text}\" \
                 switch {lang_w:.1} px, logo and gap {:.1} px)",
                width(&logo) + column_gap(sheet, &brand, ctx)
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "the site name is cut in the top bar at {PHONE_PX} px:\n{}",
        problems.join("\n")
    );
}
