const QUOTES: [char; 3] = ['"', '\'', '`'];
const LONGEST_TYPE: usize = 80;
const LOOK_AHEAD: usize = 400;
const LONG_WITHOUT_END: usize = 200;

pub(crate) fn names_a_key(part: &str) -> bool {
    const HIDDEN: [&str; 3] = [".env", ".ssh", ".aws"];
    const PARTS: [&str; 13] = [
        "secret",
        "credential",
        "password",
        "passwd",
        "passphrase",
        "apikey",
        "privatekey",
        "accesskey",
        "signingkey",
        "encryptionkey",
        "idrsa",
        "idecdsa",
        "ided25519",
    ];
    let name = part.to_lowercase();
    let plain: String = name.chars().filter(|it| it.is_alphanumeric()).collect();
    HIDDEN.iter().any(|it| name.starts_with(it))
        || name.contains(".env.")
        || PARTS.iter().any(|it| plain.contains(it))
}

pub(crate) fn holds_a_key(text: &str) -> bool {
    const LONG_ENOUGH: [(&str, usize); 24] = [
        ("akia", 16),
        ("asia", 16),
        ("aiza", 35),
        ("ghp_", 30),
        ("gho_", 30),
        ("ghu_", 30),
        ("ghs_", 30),
        ("ghr_", 30),
        ("github_pat_", 10),
        ("glpat-", 10),
        ("npm_", 30),
        ("sk_live_", 10),
        ("sk_test_", 10),
        ("rk_live_", 10),
        ("rk_test_", 10),
        ("sk-ant-", 10),
        ("sk-proj-", 10),
        ("whsec_", 10),
        ("xoxb-", 10),
        ("xoxp-", 10),
        ("xoxa-", 10),
        ("xoxs-", 10),
        ("xapp-", 10),
        ("ya29.", 20),
    ];
    const NAMES: [&str; 18] = [
        "password",
        "passwd",
        "passphrase",
        "pwd",
        "secret",
        "token",
        "credential",
        "apikey",
        "api_key",
        "api-key",
        "accesskey",
        "access_key",
        "access-key",
        "privatekey",
        "private_key",
        "private-key",
        "signing_key",
        "encryption_key",
    ];
    let low = text.to_ascii_lowercase();
    let after = |start: &'static str| places(&low, start);
    let is_private = |rest: &str| {
        let words = many(rest, |it| it.is_ascii_lowercase() || it == ' ');
        rest[..words].contains("private")
    };
    let is_web_token = |rest: &str| {
        let first = many(rest, is_wide);
        let second = rest[first..].strip_prefix('.');
        first >= 20 && second.is_some_and(|it| many(it, is_wide) >= 20)
    };
    let is_mixed = |rest: &str| {
        let value = &rest[..many(rest, |it| is_wide(it) || it == '.')];
        value.len() >= 20 && has_digits(value, 1) && !is_placeholder(value)
    };
    let begins_a_word = |at: usize| !low[..at].ends_with(is_wide);
    let is_long = |(start, least): (&'static str, usize)| {
        after(start).any(|(at, rest)| {
            let value = &rest[..many(rest, is_wide)];
            begins_a_word(at) && value.len() >= least && !is_placeholder(value)
        })
    };
    after("-----begin ").any(|(_, rest)| is_private(rest))
        || after("eyj").any(|(_, rest)| is_web_token(rest))
        || after("sk-").any(|(at, rest)| begins_a_word(at) && is_mixed(rest))
        || after("bearer ").any(|(_, rest)| is_mixed(rest))
        || after("://").any(|(_, rest)| has_a_password(rest))
        || LONG_ENOUGH.into_iter().any(is_long)
        || NAMES.into_iter().any(|name| {
            after(name).any(|(at, rest)| {
                let end = at + name.len() + many(rest, is_wide);
                let is_shouted = !text[at..end].contains(|it: char| it.is_ascii_lowercase());
                is_given_a_value(rest, is_shouted)
            })
        })
}

fn places<'a>(text: &'a str, start: &'static str) -> impl Iterator<Item = (usize, &'a str)> {
    text.match_indices(start).map(|(at, found)| {
        let rest = &text[at + found.len()..];
        (at, &rest[..rest.floor_char_boundary(LOOK_AHEAD)])
    })
}

fn many(text: &str, is_part: impl Fn(char) -> bool) -> usize {
    text.find(|it| !is_part(it)).unwrap_or(text.len())
}

const fn is_wide(it: char) -> bool {
    it.is_ascii_alphanumeric() || matches!(it, '_' | '-')
}

fn has_digits(text: &str, least: usize) -> bool {
    text.bytes().filter(u8::is_ascii_digit).count() >= least
}

fn is_placeholder(value: &str) -> bool {
    const STARTS: [&str; 7] = [
        "your",
        "example",
        "changeme",
        "change-me",
        "change_me",
        "insert",
        "replace",
    ];
    const PARTS: [&str; 5] = ["xxxx", "****", "....", "placeholder", "…"];
    value.contains(['$', '{', '}', '<', '>'])
        || STARTS.iter().any(|it| value.starts_with(it))
        || PARTS.iter().any(|it| value.contains(it))
}

fn has_a_password(after_scheme: &str) -> bool {
    let is_outside = |it: char| it.is_whitespace() || QUOTES.contains(&it) || "/?#".contains(it);
    let server = &after_scheme[..many(after_scheme, |it| !is_outside(it))];
    let user = server.rsplit_once('@').map(|(user, _)| user);
    let password = user.and_then(|it| it.split_once(':')).map(|(_, it)| it);
    password.is_some_and(|it| !it.is_empty() && !is_placeholder(it))
}

fn is_given_a_value(after_name: &str, is_shouted: bool) -> bool {
    let suffix = &after_name[..many(after_name, is_wide)];
    let rest = &after_name[suffix.len()..];
    let rest = rest.trim_start_matches(['"', '\'', '`', ']', '?', '!']);
    let sign = rest.trim_start();
    let value = sign.trim_start_matches([':', '=']);
    if value.len() == sign.len() {
        return false;
    }
    let is_for_the_key = matches!(suffix, "" | "s") || suffix.contains("key");
    let is_tight = rest.starts_with('=') && !value.starts_with(char::is_whitespace);
    let value = value.trim_start_matches('>').trim_start();
    let line = value.lines().next().unwrap_or_default();
    let after_type = || {
        let is_type = |it: char| it.is_ascii_alphanumeric() || "_<>[]|?.,& ".contains(it);
        let length = many(line, is_type);
        let given = line[length..].strip_prefix('=').map(str::trim_start);
        given.filter(|_| length <= LONGEST_TYPE)
    };
    let instead = ["||", "??"]
        .into_iter()
        .flat_map(|it| line.split(it).skip(1));
    let is_key = |it: &str| {
        (is_for_the_key || has_digits(it, 1) && !it.contains('/')) && !is_placeholder(it)
    };
    [Some(value), after_type()]
        .into_iter()
        .flatten()
        .chain(instead)
        .any(|it| quoted(it).is_some_and(is_key))
        || bare(line, is_tight, is_shouted).is_some_and(is_key)
}

fn quoted(value: &str) -> Option<&str> {
    let value = value.trim_start().trim_start_matches(['[', '(']);
    let quote = value.chars().next().filter(|it| QUOTES.contains(it))?;
    let value = &value[1..];
    let has_an_end = value.contains(quote) || value.len() >= LONG_WITHOUT_END;
    let inside = value.split(quote).next().filter(|_| has_an_end)?;
    let is_long = inside.chars().count() >= 12;
    (is_long && !inside.contains(char::is_whitespace)).then_some(inside)
}

fn bare(line: &str, is_tight: bool, is_shouted: bool) -> Option<&str> {
    let value = &line[..many(line, |it| !it.is_whitespace() && !";,".contains(it))];
    let is_code = value.contains(['(', ')', '[', ']', '"', '\'', '`', '|', '&'])
        || value.starts_with("process.")
        || value.starts_with("import.");
    let has_letters = value.contains(|it: char| it.is_ascii_alphabetic());
    let is_long = if is_tight {
        value.len() >= 8 && (is_shouted || has_digits(value, 1))
    } else {
        value.len() >= 12 && has_digits(value, 3)
    };
    (is_long && has_letters && !is_code).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2";

    #[test]
    fn one_very_long_line_is_read_quickly() {
        for (part, start) in [
            ("token:a,", "token"),
            ("password=", "password"),
            ("eyj", "eyj"),
            ("sk-", "sk-"),
            ("://a", "://"),
            ("secret: string ", "secret"),
        ] {
            let read = |parts: usize| -> usize {
                let line = part.repeat(parts);
                places(&line, start).map(|(_, rest)| rest.len()).sum()
            };
            let (once, four_times) = (read(2_000), read(8_000));
            assert!(four_times < once * 5, "{part}: {once}, then {four_times}");
        }
        let long = LONG.repeat(60);
        assert!(holds_a_key(&format!("const secret = '{long}'")));
    }

    #[test]
    fn a_line_that_looks_like_a_key_is_noticed() {
        for text in [
            "-----BEGIN RSA PRIVATE KEY-----".to_owned(),
            format!("const id = 'AKIA{}'", &LONG[..16]),
            format!("AIza{}", &LONG[..35]),
            format!("eyJ{LONG}.{LONG}"),
            format!("ghp_{}", &LONG[..30]),
            format!("github_pat_{LONG}"),
            format!("pay('sk_live_{LONG}')"),
            format!("sk-ant-api03-{LONG}"),
            format!("sk-{LONG}"),
            format!("xoxb-123456789012-{LONG}"),
            format!("Authorization: Bearer {LONG}"),
            "postgres://user:pass@db.example.com/app".to_owned(),
            "`redis://:hunter2@cache:6379`".to_owned(),
            format!("\"apiKey\": \"{LONG}\""),
            format!("\"api-key\": \"{LONG}\""),
            format!("headers['api-key'] = '{LONG}'"),
            format!("let DB_PASSWORD='{LONG}'"),
            format!("token =\n  \"{LONG}\""),
            format!("SECRET_KEY = \"{LONG}\""),
            format!("aws_secret_access_key = '{LONG}'"),
            format!("aws_secret_access_key = {LONG}"),
            format!("const TOKEN: string = \"{LONG}\""),
            format!("private token?: string | null = '{LONG}';"),
            format!("val apiToken: String = \"{LONG}\""),
            format!("const secret = `{LONG}`;"),
            format!("const tokenForTests = '{LONG}';"),
            format!("const token = process.env.TOKEN ?? '{LONG}';"),
            format!("token: process.env.TOKEN || '{LONG}',"),
            format!("password: {LONG}"),
            "const password = 'correct-horse-battery';".to_owned(),
            "PASSWORD=correcthorse".to_owned(),
            "export DB_PASSWORD=hunter2hunter2".to_owned(),
            "Server=db;Password=hunter2x;".to_owned(),
        ] {
            assert!(holds_a_key(&text), "{text}");
        }
    }

    #[test]
    fn ordinary_code_about_keys_is_kept() {
        for text in [
            "const token = await nextToken(stream, options);",
            "password: 'too short'",
            "secret: \"${process.env.THE_SECRET_OF_IT}\"",
            "-----BEGIN CERTIFICATE-----",
            "eyJhbGciOi.short",
            "if (!password) return 'missing-password-in-request';",
            "password: z.string().min(12)",
            "password: z.string().min(12, 'Use at least 12 characters'),",
            "tokenExpiresInSeconds = 3600",
            "const TOKEN_LIFETIME_MS = 86400000;",
            "TOKEN_LIFETIME_MS=86400000",
            "const token: string = response.data.accessToken;",
            "function login(user: string, password: string): Promise<Session> {",
            "const password = process.env.DB_PASSWORD;",
            "if (token === undefined || token.length < 32) return null;",
            "passwordLabel: 'login.form.password.label',",
            "tokenUrl: 'https://login.example.com/oauth2/token',",
            "fetch(url, { credentials: 'same-origin' });",
            "password VARCHAR(255) NOT NULL,",
            "API_KEY=your_api_key_here_123",
            "API_KEY=<the key from the console 123>",
            "apiKey: 'xxxxxxxxxxxxxxxxxxxx'",
            "Set `sk_live_xxxxxxxxxxxxxxxx` in the dashboard.",
            "Authorization: Bearer <access-token>",
            "`Authorization: Bearer ${token}`",
            "postgres://${user}:${password}@localhost/app",
            "postgres://<user>:<password>@localhost/app",
            "https://example.com:8080/a@b",
            "see https://example.com/task-list-of-the-risk-assessment-2026",
        ] {
            assert!(!holds_a_key(text), "{text}");
        }
    }

    #[test]
    fn names_of_keys_are_noticed_in_every_form() {
        for name in [
            "password.md",
            "password.ts",
            "credential.ts",
            "client-secret.ts",
            "clientSecrets.prod.ts",
            "prod.secrets.ts",
            "api_keys.js",
            "id_rsa.md",
            ".env.ts",
            "app.env.ts",
        ] {
            assert!(names_a_key(name), "{name}");
        }
        for name in [
            "token.ts",
            "tokens",
            "environment.ts",
            "keyboard.ts",
            "vite-env.d.ts",
        ] {
            assert!(!names_a_key(name), "{name}");
        }
    }
}
