//! Currency conversion for the launcher: parses natural queries like
//! `100 usd to eur`, `$50 in rub`, `€20 usd`, or `(12 + 8) usd -> gbp`,
//! using exchange rates cached in `$XDG_CACHE_HOME/yokoso/rates.json` and
//! refreshed lazily via `curl` when missing or older than 12 hours.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Cache validity before a background refresh is requested (12 hours).
const TTL_SECS: u64 = 12 * 3600;
const PRIMARY_URL: &str = "https://open.er-api.com/v6/latest/USD";
const FALLBACK_URL: &str = "https://cdn.jsdelivr.net/npm/@fawazahmed0/currency-api@latest/v1/currencies/usd.json";

/// Well-known ISO-4217 currency codes recognized even before rates are fetched.
const KNOWN: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ARS", "AUD", "AZN", "BAM", "BDT", "BGN", "BHD", "BRL", "BYN", "CAD", "CHF", "CLP",
    "CNY", "COP", "CZK", "DKK", "DZD", "EGP", "EUR", "GBP", "GEL", "HKD", "HRK", "HUF", "IDR", "ILS", "INR", "IQD",
    "IRR", "ISK", "JOD", "JPY", "KES", "KGS", "KRW", "KWD", "KZT", "LBP", "LKR", "MAD", "MDL", "MKD", "MNT", "MXN",
    "MYR", "NGN", "NOK", "NZD", "OMR", "PEN", "PHP", "PKR", "PLN", "QAR", "RON", "RSD", "RUB", "SAR", "SEK", "SGD",
    "THB", "TJS", "TMT", "TND", "TRY", "TWD", "UAH", "USD", "UYU", "UZS", "VND", "ZAR", "BTC", "ETH", "USDT",
];

/// Cached USD-based exchange rates (`rates["USD"] == 1.0`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rates {
    pub fetched: u64,
    pub rates: HashMap<String, f64>,
}

/// Parsed currency conversion request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub amount: f64,
    pub from: String,
    pub to: String,
}

/// Formatted conversion result ready for display and clipboard copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Converted {
    pub shown: String,
    pub about: String,
    pub copy: String,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Location of the local rates cache: `$XDG_CACHE_HOME/yokoso/rates.json`.
pub fn cache_path() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("yokoso")
        .join("rates.json")
}

impl Rates {
    /// Reads cached rates from `$XDG_CACHE_HOME/yokoso/rates.json`.
    pub fn load() -> Option<Self> {
        Self::load_from(&cache_path())
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let parsed: Self = serde_json::from_str(&text).ok()?;
        (!parsed.rates.is_empty()).then_some(parsed)
    }

    /// Writes rates atomically to `path`.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.new");
        std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Whether the cached rates are older than `TTL_SECS`.
    pub fn is_stale(&self, now: u64) -> bool {
        now.saturating_sub(self.fetched) > TTL_SECS
    }

    /// Rate lookup for an uppercase currency code.
    pub fn rate(&self, code: &str) -> Option<f64> {
        let value = *self.rates.get(code)?;
        (value.is_finite() && value > 0.0).then_some(value)
    }
}

/// Fetches latest USD-based exchange rates via `curl` and updates the local cache.
pub fn fetch() -> Option<Rates> {
    let rates = fetch_url(PRIMARY_URL)
        .and_then(|body| parse_open_er_api(&body))
        .or_else(|| fetch_url(FALLBACK_URL).and_then(|body| parse_fawaz_api(&body)))?;
    if let Err(error) = rates.save_to(&cache_path()) {
        tracing::warn!(%error, "currency rates cache not saved");
    }
    Some(rates)
}

fn fetch_url(url: &str) -> Option<String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "6", url])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_open_er_api(body: &str) -> Option<Rates> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let obj = json.get("rates")?.as_object()?;
    let mut rates = HashMap::with_capacity(obj.len());
    for (key, value) in obj {
        if let Some(rate) = value.as_f64()
            && rate.is_finite()
            && rate > 0.0
        {
            rates.insert(key.to_ascii_uppercase(), rate);
        }
    }
    (!rates.is_empty()).then(|| Rates {
        fetched: now_secs(),
        rates,
    })
}

fn parse_fawaz_api(body: &str) -> Option<Rates> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let obj = json.get("usd")?.as_object()?;
    let mut rates = HashMap::with_capacity(obj.len());
    for (key, value) in obj {
        if let Some(rate) = value.as_f64()
            && rate.is_finite()
            && rate > 0.0
        {
            rates.insert(key.to_ascii_uppercase(), rate);
        }
    }
    (!rates.is_empty()).then(|| Rates {
        fetched: now_secs(),
        rates,
    })
}

/// Resolves a currency symbol, alias, or ISO code to its uppercase code.
pub fn resolve_code(token: &str, known: Option<&Rates>) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mapped = match trimmed {
        "$" => Some("USD"),
        "€" => Some("EUR"),
        "£" => Some("GBP"),
        "¥" => Some("JPY"),
        "₽" => Some("RUB"),
        "₴" => Some("UAH"),
        "₸" => Some("KZT"),
        "₾" => Some("GEL"),
        "₺" => Some("TRY"),
        "₹" => Some("INR"),
        "₩" => Some("KRW"),
        "₿" => Some("BTC"),
        _ => None,
    };
    if let Some(code) = mapped {
        return Some(code.to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "dollar" | "dollars" | "buck" | "bucks" => Some("USD"),
        "euro" | "euros" => Some("EUR"),
        "ruble" | "rubles" | "rouble" | "roubles" => Some("RUB"),
        "pound" | "pounds" => Some("GBP"),
        "yen" => Some("JPY"),
        "yuan" | "rmb" => Some("CNY"),
        "franc" | "francs" => Some("CHF"),
        "tenge" => Some("KZT"),
        "hryvnia" => Some("UAH"),
        "lari" => Some("GEL"),
        "lira" => Some("TRY"),
        "zloty" => Some("PLN"),
        "koruna" => Some("CZK"),
        "rupee" | "rupees" => Some("INR"),
        "won" => Some("KRW"),
        "real" | "reais" => Some("BRL"),
        "peso" | "pesos" => Some("MXN"),
        "shekel" | "shekels" => Some("ILS"),
        "dram" => Some("AMD"),
        "manat" => Some("AZN"),
        "som" => Some("UZS"),
        "dinar" => Some("RSD"),
        "bitcoin" => Some("BTC"),
        "ethereum" => Some("ETH"),
        _ => None,
    };
    if let Some(code) = alias {
        return Some(code.to_owned());
    }
    if !(3..=4).contains(&trimmed.len()) || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if known.is_some_and(|r| r.rates.contains_key(&upper)) || KNOWN.contains(&upper.as_str()) {
        Some(upper)
    } else {
        None
    }
}

fn is_currency_symbol(c: char) -> bool {
    matches!(c, '$' | '€' | '£' | '¥' | '₽' | '₴' | '₸' | '₾' | '₺' | '₹' | '₩' | '₿')
}

/// Evaluates an amount string: plain number (`.` or `,` decimal, optional `_`)
/// or arithmetic expression via `crate::calc::eval`.
fn parse_amount(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace('_', "");
    if cleaned.is_empty() {
        return None;
    }
    let normalized = cleaned.replace(',', ".");
    if let Ok(value) = normalized.parse::<f64>()
        && value.is_finite()
    {
        return Some(value);
    }
    crate::calc::eval(&cleaned)
}

/// Parses a currency conversion query.
///
/// Supported forms:
/// - `100 usd to eur`, `100 USD in RUB`, `100 usd -> eur`, `100 usd = eur`, `100 usd eur`
/// - `$100 to eur`, `100$ eur`, `€50 in $`, `5000₽ to usd`
/// - `(10 + 15) * 2 usd to eur`
/// - `100 usd` / `$100` when `default_to` is configured to a valid target currency
pub fn parse(text: &str, default_to: &str, known: Option<&Rates>) -> Option<Request> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }

    // Separate attached currency symbols (`$100`, `100$`, `€50`, `->`, `=>`) into tokens.
    let mut spaced = String::with_capacity(trimmed.len() + 8);
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if (c == '-' || c == '=') && chars.get(i + 1) == Some(&'>') {
            spaced.push(' ');
            spaced.push(c);
            spaced.push('>');
            spaced.push(' ');
            i += 2;
        } else if c == '=' {
            spaced.push(' ');
            spaced.push('=');
            spaced.push(' ');
            i += 1;
        } else if is_currency_symbol(c) {
            spaced.push(' ');
            spaced.push(c);
            spaced.push(' ');
            i += 1;
        } else {
            spaced.push(c);
            i += 1;
        }
    }

    // Also split trailing alphabetic currency code glued to digits (e.g. `100usd` -> `100 usd`).
    let mut tokens: Vec<String> = Vec::new();
    for raw in spaced.split_whitespace() {
        if let Some(split) = raw.find(|c: char| c.is_ascii_alphabetic())
            && split > 0
            && raw[..split]
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '_'))
            && raw[split..].chars().all(|c| c.is_ascii_alphabetic())
        {
            tokens.push(raw[..split].to_owned());
            tokens.push(raw[split..].to_owned());
        } else {
            tokens.push(raw.to_owned());
        }
    }
    if tokens.len() < 2 {
        return None;
    }

    // Case 1: prefix symbol before amount, e.g. `$ 100 to eur`, `$ 100 eur`, or `$ 100` (with default_to).
    if let Some(from) = resolve_code(&tokens[0], known)
        && tokens[0].chars().count() == 1
        && is_currency_symbol(tokens[0].chars().next().unwrap_or(' '))
    {
        return parse_after_prefix_from(from, &tokens[1..], default_to, known);
    }

    // Case 2: `<amount expr> <from> [connector] <to>` or `<amount expr> <from>` (with default_to).
    // Try explicit target first: last token is `<to>`.
    if tokens.len() >= 3
        && let Some(to) = resolve_code(tokens.last()?, known)
    {
        let before_to = &tokens[..tokens.len() - 1];
        let before_conn = if before_to
            .last()
            .is_some_and(|w| matches!(w.to_ascii_lowercase().as_str(), "to" | "in" | "as" | "->" | "=>" | "="))
        {
            &before_to[..before_to.len() - 1]
        } else {
            before_to
        };
        if before_conn.len() >= 2
            && let Some(from) = resolve_code(before_conn.last()?, known)
            && let Some(amount) = parse_amount(&before_conn[..before_conn.len() - 1].join(" "))
        {
            return Some(Request { amount, from, to });
        }
    }

    // Case 3: single-currency shorthand `<amount expr> <from>` when `default_to` is configured.
    if !default_to.trim().is_empty()
        && let Some(to) = resolve_code(default_to, known)
        && let Some(from) = resolve_code(tokens.last()?, known)
        && from != to
        && let Some(amount) = parse_amount(&tokens[..tokens.len() - 1].join(" "))
    {
        return Some(Request { amount, from, to });
    }

    None
}

fn parse_after_prefix_from(from: String, rest: &[String], default_to: &str, known: Option<&Rates>) -> Option<Request> {
    if rest.is_empty() {
        return None;
    }
    // `$ 100 [to|in|->|=>|=] eur`
    if rest.len() >= 2
        && let Some(to) = resolve_code(rest.last()?, known)
    {
        let before_to = &rest[..rest.len() - 1];
        let expr_tokens = if before_to
            .last()
            .is_some_and(|w| matches!(w.to_ascii_lowercase().as_str(), "to" | "in" | "as" | "->" | "=>" | "="))
        {
            &before_to[..before_to.len() - 1]
        } else {
            before_to
        };
        if let Some(amount) = parse_amount(&expr_tokens.join(" ")) {
            return Some(Request { amount, from, to });
        }
    }
    // `$ 100` with configured `default_to`
    if !default_to.trim().is_empty()
        && let Some(to) = resolve_code(default_to, known)
        && from != to
        && let Some(amount) = parse_amount(&rest.join(" "))
    {
        return Some(Request { amount, from, to });
    }
    None
}

/// Formats a currency value cleanly for display and copying.
fn format_money(value: f64) -> String {
    let abs = value.abs();
    if abs == 0.0 {
        return "0".into();
    }
    if abs < 0.01 {
        let s = format!("{value:.6}");
        return s.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if abs < 1.0 {
        let s = format!("{value:.4}");
        return s.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    format!("{value:.2}")
}

fn format_rate(rate: f64) -> String {
    let s = if rate.abs() >= 100.0 {
        format!("{rate:.2}")
    } else if rate.abs() >= 1.0 {
        format!("{rate:.4}")
    } else {
        format!("{rate:.6}")
    };
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Converts `request` using `rates`.
pub fn convert(request: &Request, rates: &Rates) -> Option<Converted> {
    let from_rate = rates.rate(&request.from)?;
    let to_rate = rates.rate(&request.to)?;
    let unit = to_rate / from_rate;
    let value = request.amount * unit;
    if !value.is_finite() {
        return None;
    }
    let copy = format_money(value);
    let shown = format!("= {copy} {}", request.to);
    let amount_str = crate::calc::show(request.amount);
    let about = format!(
        "{amount_str} {} \u{2192} {} \u{b7} 1 {} = {} {} \u{b7} Return copies",
        request.from,
        request.to,
        request.from,
        format_rate(unit),
        request.to
    );
    Some(Converted { shown, about, copy })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rates() -> Rates {
        Rates {
            fetched: now_secs(),
            rates: HashMap::from([
                ("USD".into(), 1.0),
                ("EUR".into(), 0.92),
                ("RUB".into(), 90.0),
                ("GBP".into(), 0.79),
                ("JPY".into(), 150.0),
                ("KZT".into(), 500.0),
                ("GEL".into(), 2.7),
            ]),
        }
    }

    #[test]
    fn parses_words_symbols_arrows_and_expressions() {
        let rates = sample_rates();
        assert_eq!(
            parse("100 usd to eur", "", Some(&rates)),
            Some(Request {
                amount: 100.0,
                from: "USD".into(),
                to: "EUR".into(),
            })
        );
        assert_eq!(
            parse("$50 in rub", "", Some(&rates)),
            Some(Request {
                amount: 50.0,
                from: "USD".into(),
                to: "RUB".into(),
            })
        );
        assert_eq!(
            parse("5000₽ to $", "", Some(&rates)),
            Some(Request {
                amount: 5000.0,
                from: "RUB".into(),
                to: "USD".into(),
            })
        );
        assert_eq!(
            parse("100usd -> gel", "", Some(&rates)),
            Some(Request {
                amount: 100.0,
                from: "USD".into(),
                to: "GEL".into(),
            })
        );
        assert_eq!(
            parse("(10 + 15) * 2 eur rub", "", Some(&rates)),
            Some(Request {
                amount: 50.0,
                from: "EUR".into(),
                to: "RUB".into(),
            })
        );
        assert_eq!(
            parse("12,5€ to usd", "", Some(&rates)),
            Some(Request {
                amount: 12.5,
                from: "EUR".into(),
                to: "USD".into(),
            })
        );
    }

    #[test]
    fn default_currency_shorthand_works_when_configured() {
        let rates = sample_rates();
        assert_eq!(parse("100 usd", "", Some(&rates)), None);
        assert_eq!(
            parse("100 usd", "EUR", Some(&rates)),
            Some(Request {
                amount: 100.0,
                from: "USD".into(),
                to: "EUR".into(),
            })
        );
        assert_eq!(
            parse("$25", "EUR", Some(&rates)),
            Some(Request {
                amount: 25.0,
                from: "USD".into(),
                to: "EUR".into(),
            })
        );
        // Same currency as default_to is skipped.
        assert_eq!(parse("100 eur", "EUR", Some(&rates)), None);
    }

    #[test]
    fn rejects_non_currency_queries() {
        let rates = sample_rates();
        for bad in [
            "7zip",
            "2048",
            "1password",
            "10 km to miles",
            "42",
            "hello world",
            "100 foo to bar",
        ] {
            assert_eq!(parse(bad, "EUR", Some(&rates)), None, "should reject {bad:?}");
        }
    }

    #[test]
    fn converts_and_formats_accurately() {
        let rates = sample_rates();
        let req = parse("100 usd to eur", "", Some(&rates)).unwrap();
        let out = convert(&req, &rates).unwrap();
        assert_eq!(out.shown, "= 92.00 EUR");
        assert_eq!(out.copy, "92.00");
        assert!(out.about.contains("100 USD \u{2192} EUR"));
        assert!(out.about.contains("1 USD = 0.92 EUR"));

        let small = parse("1 jpy to usd", "", Some(&rates)).unwrap();
        let out_small = convert(&small, &rates).unwrap();
        assert_eq!(out_small.copy, "0.006667");
    }

    #[test]
    fn cache_round_trips_and_parses_both_api_shapes() {
        let open = r#"{"result":"success","rates":{"USD":1,"EUR":0.91}}"#;
        let parsed = parse_open_er_api(open).unwrap();
        assert_eq!(parsed.rate("EUR"), Some(0.91));

        let fawaz = r#"{"date":"2026-12-03","usd":{"eur":0.92,"btc":0.00001}}"#;
        let parsed2 = parse_fawaz_api(fawaz).unwrap();
        assert_eq!(parsed2.rate("EUR"), Some(0.92));
        assert_eq!(parsed2.rate("BTC"), Some(0.00001));

        let tmp = std::env::temp_dir().join(format!("yokoso-rates-test-{}.json", std::process::id()));
        parsed.save_to(&tmp).unwrap();
        let loaded = Rates::load_from(&tmp).unwrap();
        assert_eq!(loaded.rate("EUR"), Some(0.91));
        std::fs::remove_file(&tmp).unwrap();
    }
}
