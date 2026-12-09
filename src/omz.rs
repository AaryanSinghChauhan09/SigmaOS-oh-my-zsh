//! Oh My Zsh model — `.zshrc` settings, plugin/theme registry,
//! `.zsh-theme` prompt-segment parsing, and theme metadata.

use std::collections::BTreeMap;

// ---------- .zshrc ----------

/// Parsed `.zshrc` (simplified): assignments, options, plugin lists.
#[derive(Debug, Clone, Default)]
pub struct Zshrc {
    /// `export KEY=VALUE` / `KEY=VALUE` assignments (uppercased keys).
    pub vars: BTreeMap<String, String>,
    /// `plugins=(git ...)` list.
    pub plugins: Vec<String>,
    /// `ZSH_THEME="name"`.
    pub theme: Option<String>,
    /// `source ~/...` lines.
    pub sources: Vec<String>,
    /// `setopt`/`unsetopt` options.
    pub setopts: Vec<String>,
    pub unsetopts: Vec<String>,
    /// Aliases: name → expansion.
    pub aliases: BTreeMap<String, String>,
    /// `fpath` entries.
    pub fpath: Vec<String>,
}

/// Parse .zshrc text.
pub fn parse_zshrc(text: &str) -> Zshrc {
    let mut rc = Zshrc::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // strip trailing comment (naive: ` #`)
        let line = match line.find(" #") {
            Some(i) => &line[..i],
            None => line,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // alias name='value' | alias name=value
        if let Some(rest) = line.strip_prefix("alias ") {
            if let Some(eq) = rest.find('=') {
                let name = rest[..eq].trim().to_string();
                let mut val = rest[eq + 1..].trim().to_string();
                // strip quotes
                if val.len() >= 2
                    && ((val.starts_with('\'') && val.ends_with('\''))
                        || (val.starts_with('"') && val.ends_with('"')))
                {
                    val = val[1..val.len() - 1].to_string();
                }
                rc.aliases.insert(name, val);
            }
            continue;
        }
        // source / . file
        if let Some(rest) = line
            .strip_prefix("source ")
            .or_else(|| line.strip_prefix(". "))
        {
            rc.sources
                .push(rest.trim().trim_matches('"').trim_matches('\'').to_string());
            continue;
        }
        // setopt/unsetopt
        if let Some(rest) = line.strip_prefix("setopt ") {
            rc.setopts
                .extend(rest.split_whitespace().map(str::to_string));
            continue;
        }
        if let Some(rest) = line.strip_prefix("unsetopt ") {
            rc.unsetopts
                .extend(rest.split_whitespace().map(str::to_string));
            continue;
        }
        // plugins=(a b c)
        if let Some(rest) = line.strip_prefix("plugins=(") {
            let inner = rest.trim_end_matches(')').trim_end_matches(')').trim();
            rc.plugins = inner.split_whitespace().map(str::to_string).collect();
            continue;
        }
        // fpath+=(...)
        if let Some(rest) = line.strip_prefix("fpath+=(") {
            let inner = rest.trim_end_matches(')').trim();
            rc.fpath
                .extend(inner.split_whitespace().map(str::to_string));
            continue;
        }
        // KEY=VALUE or export KEY=VALUE
        let (exported, kv) = match line.strip_prefix("export ") {
            Some(r) => (true, r),
            None => (false, line),
        };
        if let Some(eq) = kv.find('=') {
            let key = kv[..eq]
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_uppercase();
            let mut val = kv[eq + 1..].trim().to_string();
            if val.len() >= 2
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = val[1..val.len() - 1].to_string();
            }
            let _ = exported;
            if key == "ZSH_THEME" {
                rc.theme = Some(val.clone());
            }
            rc.vars.insert(key, val);
        }
    }
    rc
}

impl Zshrc {
    /// Is a plugin enabled?
    pub fn has_plugin(&self, name: &str) -> bool {
        self.plugins.iter().any(|p| p == name)
    }
    /// Effective ZSH_THEME (var or theme field).
    pub fn theme_name(&self) -> Option<&str> {
        self.theme
            .as_deref()
            .or_else(|| self.vars.get("ZSH_THEME").map(String::as_str))
    }
}

// ---------- .zsh-theme ----------

/// A prompt segment in a theme file.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptSegment {
    /// e.g. `%m`, `%~`, `%#`, `%*`, `%n`, `%j`.
    pub token: String,
    /// Following literal text up to next `%` or `$(`.
    pub text: String,
}

/// Parsed `.zsh-theme`: PROMPT variable + segments + functions.
#[derive(Debug, Clone, Default)]
pub struct Theme {
    /// PROMPT / PROMPT2 / RPS1 / SPROMPT values.
    pub prompts: BTreeMap<String, String>,
    /// `PROMPT='%m%# '` style segments expanded.
    pub segments: Vec<PromptSegment>,
    /// Theme name from `zsh_theme_meta` or filename.
    pub name: Option<String>,
    /// Helper functions defined.
    pub functions: Vec<String>,
    /// `typeset`/`local` color vars.
    pub vars: BTreeMap<String, String>,
}

/// Parse a .zsh-theme file.
pub fn parse_theme(text: &str, name_hint: Option<&str>) -> Theme {
    let mut t = Theme {
        name: name_hint.map(str::to_string),
        ..Default::default()
    };
    let mut depth = 0i32;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let top_level = depth == 0;
        // crude brace-depth tracking for function bodies
        let opens = line.matches('{').count() as i32;
        let closes = line.matches('}').count() as i32;
        // function name() { ... } — single line approx
        if line.contains('(') && line.contains(')') && line.ends_with('{') {
            let fname = line.split('(').next().unwrap_or("").trim().to_string();
            if !fname.is_empty() && fname != "if" && fname != "while" {
                t.functions.push(fname);
            }
            depth += opens - closes;
            continue;
        }
        if !top_level {
            depth += opens - closes;
            continue; // inside function body — skip top-level statements
        }
        // PROMPT='...' or PROMPT="..." or PROMPT=...
        for var in ["PROMPT", "PROMPT2", "RPS1", "SPROMPT", "PS1", "PS2"] {
            if let Some(rest) = line.strip_prefix(var) {
                if !rest.starts_with('=') {
                    continue;
                }
                if let Some(eq) = rest.find('=') {
                    let mut val = rest[eq + 1..].trim().to_string();
                    if val.len() >= 2
                        && ((val.starts_with('\'') && val.ends_with('\''))
                            || (val.starts_with('"') && val.ends_with('"')))
                    {
                        val = val[1..val.len() - 1].to_string();
                    }
                    t.prompts.insert(var.to_string(), val.clone());
                    if var == "PROMPT" || var == "PS1" {
                        t.segments = tokenize_prompt(&val);
                    }
                }
            }
        }
        // typeset -A / local / typeset VAR=value
        if let Some(rest) = line
            .strip_prefix("typeset ")
            .or_else(|| line.strip_prefix("local "))
        {
            if let Some(eq) = rest.find('=') {
                let k = rest[..eq]
                    .trim()
                    .trim_start_matches('-')
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .to_uppercase();
                let v = rest[eq + 1..]
                    .trim()
                    .trim_matches('\'')
                    .trim_matches('"')
                    .to_string();
                if !k.is_empty() {
                    t.vars.insert(k, v);
                }
            }
        }
        // zsh_theme_meta name 'x'
        if let Some(rest) = line.strip_prefix("zsh_theme_meta ") {
            // zsh_theme_meta name 'theme-name'
            if rest.contains("name") {
                if let Some(q1) = rest.find('\'') {
                    if let Some(q2) = rest[q1 + 1..].find('\'') {
                        t.name = Some(rest[q1 + 1..q1 + 1 + q2].to_string());
                    }
                }
            }
        }
    }
    t
}

/// Tokenize PROMPT into segments: `%x` tokens and literal text.
#[allow(clippy::while_let_on_iterator)]
pub fn tokenize_prompt(prompt: &str) -> Vec<PromptSegment> {
    let mut segs = Vec::new();
    let mut cur_text = String::new();
    let mut chars = prompt.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            // zsh prompt escapes: %X, %{...%}, %(...)%X, %<...>
            let tok = match chars.peek() {
                Some('{') => {
                    chars.next();
                    let mut t = String::from("%{");
                    #[allow(clippy::while_let_on_iterator)]
                    while let Some(n) = chars.next() {
                        t.push(n);
                        if n == '%' {
                            if let Some('}') = chars.peek() {
                                t.push('}');
                                chars.next();
                                break;
                            }
                        }
                    }
                    t
                }
                Some('(') => {
                    chars.next();
                    let mut t = String::from("%(");
                    let mut depth = 1;
                    for n in chars.by_ref() {
                        t.push(n);
                        match n {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    // trailing %X after )
                    if let Some(n) = chars.next() {
                        t.push(n);
                    }
                    t
                }
                Some('<') => {
                    chars.next();
                    let mut t = String::from("%<");
                    for n in chars.by_ref() {
                        t.push(n);
                        if n == '>' {
                            break;
                        }
                    }
                    t
                }
                Some(_) => {
                    let mut t = String::from("%");
                    if let Some(n) = chars.next() {
                        t.push(n);
                    }
                    t
                }
                None => "%".to_string(),
            };
            segs.push(PromptSegment {
                token: tok,
                text: std::mem::take(&mut cur_text),
            });
        } else if c == '$' {
            // $(cmd) — treat as token-ish
            let mut tok = String::from("$");
            while let Some(&n) = chars.peek() {
                if n == ')' {
                    chars.next();
                    tok.push(')');
                    break;
                }
                tok.push(n);
                chars.next();
            }
            segs.push(PromptSegment {
                token: tok,
                text: std::mem::take(&mut cur_text),
            });
        } else {
            cur_text.push(c);
        }
    }
    if !cur_text.is_empty() {
        segs.push(PromptSegment {
            token: String::new(),
            text: cur_text,
        });
    }
    segs
}

/// Common prompt tokens and their meanings.
pub fn token_meaning(tok: &str) -> &'static str {
    match tok {
        "%m" => "hostname (short)",
        "%M" => "hostname (full)",
        "%~" => "cwd with ~ for home",
        "%/" => "cwd absolute",
        "%#" => "prompt char (# for root, % otherwise)",
        "%$" => "prompt char (# root, $ user)",
        "%n" => "username",
        "%N" => "script/dir name",
        "%j" => "jobs count",
        "%!" => "history event num",
        "%?" => "last exit status",
        "%*" => "truncated cwd",
        "%d" => "cwd",
        "%D" => "cwd with ~",
        "%T" => "time",
        "%F" => "git branch (with prompt_git)",
        "%B" => "bold on",
        "%b" => "bold off",
        "%K" => "color start",
        "%k" => "color end",
        "%{" => "escape start",
        "%}" => "escape end",
        "%" => "literal %",
        "%(" => "start subst",
        _ => "unknown",
    }
}

/// Render prompt segments to an ANSI-ish template (colors as placeholders).
pub fn render_prompt(theme: &Theme) -> String {
    let prompt = theme
        .prompts
        .get("PROMPT")
        .or_else(|| theme.prompts.get("PS1"))
        .cloned()
        .unwrap_or_default();
    let mut out = String::new();
    for seg in tokenize_prompt(&prompt) {
        if seg.token.is_empty() {
            out.push_str(&seg.text);
        } else {
            out.push_str(&format!("{{{}}}", seg.token));
        }
    }
    out
}

// ---------- plugins ----------

/// Plugin manifest (plugin.zsh or .plugin file).
#[derive(Debug, Clone, Default)]
pub struct Plugin {
    pub name: String,
    /// `zsh-users` style description from first comment lines.
    pub description: Option<String>,
    /// Dependencies on other plugins.
    pub depends: Vec<String>,
    /// Required env vars.
    pub env_vars: Vec<String>,
    /// Whether plugin is bundled (in OMZ repo) or custom.
    pub bundled: bool,
}

/// Parse a plugin's `.plugin` manifest file.
pub fn parse_plugin_manifest(text: &str, name: &str, bundled: bool) -> Plugin {
    let mut p = Plugin {
        name: name.to_string(),
        bundled,
        ..Default::default()
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(desc) = line.strip_prefix('#') {
            let d = desc.trim();
            if !d.is_empty() && !d.starts_with('!') && p.description.is_none() {
                p.description = Some(d.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("depends=(") {
            p.depends = rest
                .trim_end_matches(')')
                .split_whitespace()
                .map(str::to_string)
                .collect();
        }
        if let Some(rest) = line.strip_prefix("requires=(") {
            p.env_vars = rest
                .trim_end_matches(')')
                .split_whitespace()
                .map(str::to_string)
                .collect();
        }
    }
    p
}

/// Check plugin dependency closure for a plugin list.
pub fn plugin_closure(
    requested: &[String],
    available: &dyn Fn(&str) -> Option<Plugin>,
) -> (Vec<String>, Vec<String>) {
    let mut order = Vec::new();
    let mut missing = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    fn visit(
        name: &str,
        available: &dyn Fn(&str) -> Option<Plugin>,
        order: &mut Vec<String>,
        missing: &mut Vec<String>,
        seen: &mut std::collections::BTreeSet<String>,
    ) {
        if !seen.insert(name.to_string()) {
            return;
        }
        match available(name) {
            Some(p) => {
                for dep in &p.depends {
                    visit(dep, available, order, missing, seen);
                }
                order.push(name.to_string());
            }
            None => missing.push(name.to_string()),
        }
    }
    for r in requested {
        visit(r, available, &mut order, &mut missing, &mut seen);
    }
    (order, missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZSHRC: &str = r#"
# my config
export EDITOR=vim
export PATH="$HOME/bin:$PATH"
ZSH_THEME="powerlevel10k/powerlevel10k"
plugins=(git docker zsh-autosuggestions)
alias ll='ls -la'
alias gs='git status'
source ~/oh-my-zsh/custom/functions.sh
fpath+=(~/custom/functions)
setopt autocd
unsetopt beep
"#;

    #[test]
    fn zshrc_parse() {
        let rc = parse_zshrc(ZSHRC);
        assert_eq!(rc.vars.get("EDITOR").map(String::as_str), Some("vim"));
        assert_eq!(rc.theme_name(), Some("powerlevel10k/powerlevel10k"));
        assert!(rc.has_plugin("git"));
        assert!(rc.has_plugin("docker"));
        assert!(!rc.has_plugin("npm"));
        assert_eq!(rc.aliases.get("ll").map(String::as_str), Some("ls -la"));
        assert_eq!(rc.sources.len(), 1);
        assert_eq!(rc.fpath.len(), 1);
        assert!(rc.setopts.contains(&"autocd".to_string()));
        assert!(rc.unsetopts.contains(&"beep".to_string()));
    }

    const THEME: &str = r#"
zsh_theme_meta name 'sigmaos'
PROMPT='%F{cyan}%m%f %F{yellow}%~%f %# '
PROMPT2='> '
RPS1='%*'
typeset -A MAGENTA="%F{magenta}"
_build_prompt() {
  # build segments
  PROMPT="${MAGENTA}%m%f "
}
"#;

    #[test]
    fn theme_parse() {
        let t = parse_theme(THEME, Some("sigmaos.zsh-theme"));
        assert_eq!(t.name.as_deref(), Some("sigmaos"));
        assert!(t.prompts.contains_key("PROMPT"));
        assert!(t.prompts.contains_key("RPS1"));
        assert!(t.functions.contains(&"_build_prompt".to_string()));
        assert_eq!(
            t.vars.get("MAGENTA").map(String::as_str),
            Some("%F{magenta}")
        );
        assert!(!t.segments.is_empty());
        // first segment is %F{cyan}
        assert!(t.segments.iter().any(|s| s.token.contains("%F")));
    }

    #[test]
    fn prompt_tokens() {
        let segs = tokenize_prompt("%m%# %~ $([ -t 1 ] && echo tty)");
        assert!(segs.iter().any(|s| s.token == "%m"));
        assert!(segs.iter().any(|s| s.token == "%#"));
        assert!(segs.iter().any(|s| s.token.starts_with("$(")));
        assert_eq!(token_meaning("%m"), "hostname (short)");
        let rendered = render_prompt(&parse_theme("PROMPT='%m%# '", None));
        assert!(rendered.contains("{%m}"));
    }

    #[test]
    fn plugin_manifest() {
        let p = parse_plugin_manifest("# Git aliases and commands\ndepends=(git)\n", "git", true);
        assert_eq!(p.name, "git");
        assert_eq!(p.description.as_deref(), Some("Git aliases and commands"));
        assert_eq!(p.depends, vec!["git".to_string()]);
        assert!(p.bundled);
    }

    #[test]
    fn plugin_deps() {
        let plugins: std::collections::BTreeMap<String, Plugin> = [
            (
                "a".to_string(),
                Plugin {
                    name: "a".into(),
                    depends: vec!["b".into()],
                    ..Default::default()
                },
            ),
            (
                "b".to_string(),
                Plugin {
                    name: "b".into(),
                    ..Default::default()
                },
            ),
        ]
        .into_iter()
        .collect();
        let (order, missing) = plugin_closure(&["a".to_string(), "b".to_string()], &|n| {
            plugins.get(n).cloned()
        });
        assert!(missing.is_empty());
        // b before a (dep first)
        let pos_b = order.iter().position(|x| x == "b").unwrap();
        let pos_a = order.iter().position(|x| x == "a").unwrap();
        assert!(pos_b < pos_a);
        let (_, missing2) = plugin_closure(&["nope".to_string()], &|n| plugins.get(n).cloned());
        assert_eq!(missing2, vec!["nope".to_string()]);
    }
}
