//! L2 grounding: check a candidate against Wikidata and Wikipedia.
//!
//! A Wikidata item only counts as a match when its label matches the candidate title and,
//! when the candidate names a creator, its creator (P170, or architect P84) matches that
//! creator's surname. Taking the first search hit blindly "confirmed" Max Ernst's The Kiss
//! for a Klimt and found nothing for Bruegel's Tower of Babel (live test 2026-12-02).
//! `Ok(None)` means Wikidata was asked and has no matching work; network trouble is an error.
use crate::error::LensError;
use crate::identify::{Basis, IdentifyResult, Verdict};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(12);
/// Collection packs run one large SPARQL query; the query service often needs more than
/// 12 s for it (pack build timed out on 2026-12-02).
pub const PACK_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_CANDIDATES: usize = 15;
/// Languages whose labels and aliases count for title matching. The model may name a work
/// in any of them ("Der Kuss", "Saliera"); live test 2026-12-02 missed both on English only.
const TITLE_LANGS: &[&str] = &["en", "de", "fr", "it", "es", "nl"];

/// Wikidata classes (P31) that count as an artwork when no creator is given to check.
/// Verified against Wikidata on 2026-12-02.
pub const ARTWORK_CLASSES: &[&str] = &[
    "Q3305213",  // painting
    "Q860861",   // sculpture
    "Q838948",   // work of art
    "Q93184",    // drawing
    "Q11060274", // print
    "Q4502142",  // visual artwork
    "Q179700",   // statue
    "Q15711026", // altarpiece
];

const NAME_STOP: &[&str] = &[
    "the",
    "elder",
    "younger",
    "van",
    "von",
    "der",
    "den",
    "de",
    "del",
    "della",
    "di",
    "da",
    "la",
    "le",
    "workshop",
    "circle",
    "follower",
    "school",
    "master",
    "after",
    "attributed",
    // "the Elder" / "the Younger" in German, Dutch and French
    "aeltere",
    "altere",
    "ältere",
    "juengere",
    "jungere",
    "jüngere",
    "oude",
    "jonge",
    "ancien",
    "jeune",
];

const PLACE_STOP: &[&str] = &[
    "museum",
    "museo",
    "musee",
    "galerie",
    "gallery",
    "galleria",
    "national",
    "nationale",
    "collection",
    "sammlung",
    "vienna",
    "wien",
    "paris",
    "london",
    "madrid",
    "upper",
    "lower",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcedFact {
    pub field: String,
    pub value: String,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingInfo {
    pub query: String,
    pub qid: String,
    pub label: String,
    pub description: String,
    /// True when the candidate named a creator and Wikidata's creator matches it.
    #[serde(default)]
    pub creator_confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inception: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wikipedia_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wikipedia_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wikipedia_extract: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sourced_facts: Vec<SourcedFact>,
}

pub trait KnowledgeTransport {
    fn get_json(&self, url: &str) -> Result<Value, LensError>;
}

pub struct HttpKnowledgeClient {
    client: reqwest::blocking::Client,
}

/// Load extra root CA certificates from `SSL_CERT_FILE` / `REQUESTS_CA_BUNDLE` when set.
pub(crate) fn apply_env_ca(
    mut b: reqwest::blocking::ClientBuilder,
) -> reqwest::blocking::ClientBuilder {
    let ca_path = std::env::var("SSL_CERT_FILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("REQUESTS_CA_BUNDLE")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    if let Some(p) = ca_path {
        if let Ok(pem) = std::fs::read(&p) {
            if let Ok(certs) = reqwest::Certificate::from_pem_bundle(&pem) {
                for cert in certs {
                    b = b.add_root_certificate(cert);
                }
            } else if let Ok(cert) = reqwest::Certificate::from_pem(&pem) {
                b = b.add_root_certificate(cert);
            }
        }
    }
    b
}

impl HttpKnowledgeClient {
    pub fn new() -> Result<Self, LensError> {
        Self::with_timeout(TIMEOUT)
    }

    /// For slow calls such as the collection-pack SPARQL query (`PACK_TIMEOUT`).
    pub fn with_timeout(timeout: Duration) -> Result<Self, LensError> {
        let client = apply_env_ca(
            reqwest::blocking::Client::builder()
                .connect_timeout(TIMEOUT)
                .timeout(timeout)
                .user_agent(
                    "lenscraft/0.1 (local museum lens; https://github.com/sandraschi/lenscraft)",
                ),
        )
        .build()
        .map_err(|e| LensError::Offline(format!("knowledge client: {e}")))?;
        Ok(Self { client })
    }
}

impl KnowledgeTransport for HttpKnowledgeClient {
    fn get_json(&self, url: &str) -> Result<Value, LensError> {
        let resp =
            self.client.get(url).send().map_err(|e| {
                LensError::Offline(format!("knowledge request failed ({url}): {e}"))
            })?;
        let status = resp.status();
        let text = resp
            .text()
            .map_err(|e| LensError::Protocol(format!("knowledge read failed: {e}")))?;
        if !status.is_success() {
            return Err(LensError::Protocol(format!(
                "knowledge {status} for {url}: {}",
                text.chars().take(200).collect::<String>()
            )));
        }
        serde_json::from_str(&text)
            .map_err(|e| LensError::Protocol(format!("knowledge invalid json: {e}")))
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn name_words(s: &str) -> Vec<String> {
    norm(s)
        .split(' ')
        .filter(|w| w.chars().count() >= 3 && !NAME_STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// The candidate's surname (its last distinctive name word) must be one of the words of
/// Wikidata's creator. "Pieter Bruegel the Elder" -> "bruegel"; a shared first name such
/// as "Pieter" (Bruegel vs de Hooch) is not enough.
pub fn creator_matches(candidate: &str, wikidata_creator: &str) -> bool {
    let Some(surname) = name_words(candidate).pop() else {
        return false;
    };
    name_words(wikidata_creator).contains(&surname)
}

/// 3 = same title, 2 = one contains the other, 1 = at least half the long title words
/// shared, 0 = no match.
pub fn title_score(title: &str, label: &str) -> u8 {
    let t = norm(title);
    let l = norm(label);
    if t.is_empty() || l.is_empty() {
        return 0;
    }
    if t == l {
        return 3;
    }
    if format!(" {l} ").contains(&format!(" {t} ")) || format!(" {t} ").contains(&format!(" {l} "))
    {
        return 2;
    }
    let words: Vec<&str> = t.split(' ').filter(|w| w.chars().count() >= 4).collect();
    if words.is_empty() {
        return 0;
    }
    let label_words: Vec<&str> = l.split(' ').collect();
    let hit = words.iter().filter(|w| label_words.contains(w)).count();
    u8::from(hit >= 1 && hit * 2 >= words.len())
}

/// The visitor's place names the collection: a distinctive collection word appears in it.
pub fn place_matches(place: &str, collection: &str) -> bool {
    let p = norm(place);
    let place_words: Vec<&str> = p.split(' ').collect();
    norm(collection)
        .split(' ')
        .filter(|w| w.chars().count() >= 5 && !PLACE_STOP.contains(w))
        .any(|w| place_words.contains(&w))
}

fn claim_ids(entity: &Value, prop: &str) -> Vec<String> {
    entity
        .pointer(&format!("/claims/{prop}"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    c.pointer("/mainsnak/datavalue/value/id")
                        .and_then(Value::as_str)
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn first_claim_time(entity: &Value, prop: &str) -> Option<String> {
    let raw = entity
        .pointer(&format!("/claims/{prop}/0/mainsnak/datavalue/value/time"))
        .and_then(Value::as_str)?;
    let trimmed = raw.trim_start_matches('+');
    Some(
        trimmed
            .split('T')
            .next()
            .unwrap_or(trimmed)
            .trim_end_matches("-00")
            .trim_end_matches("-00")
            .to_string(),
    )
}

fn labels_of(entity: &Value, lang: &str) -> Vec<String> {
    [lang, "en"]
        .iter()
        .filter_map(|l| {
            entity
                .pointer(&format!("/labels/{l}/value"))
                .and_then(Value::as_str)
        })
        .map(str::to_string)
        .collect()
}

/// Every label and alias in the title languages, for matching a title given in any of them.
fn title_names(entity: &Value, lang: &str) -> Vec<String> {
    let mut out = labels_of(entity, lang);
    for l in TITLE_LANGS {
        if let Some(v) = entity
            .pointer(&format!("/labels/{l}/value"))
            .and_then(Value::as_str)
        {
            out.push(v.to_string());
        }
        if let Some(a) = entity
            .pointer(&format!("/aliases/{l}"))
            .and_then(Value::as_array)
        {
            out.extend(
                a.iter()
                    .filter_map(|x| x.get("value").and_then(Value::as_str))
                    .map(str::to_string),
            );
        }
    }
    out
}
fn best_label(entity: &Value, lang: &str) -> Option<String> {
    labels_of(entity, lang).into_iter().next()
}

/// Labels for a batch of entity ids, one request.
fn fetch_labels(
    t: &dyn KnowledgeTransport,
    ids: &[String],
    lang: &str,
) -> Result<std::collections::HashMap<String, String>, LensError> {
    let mut out = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=labels&languages={}|en&format=json",
        ids.join("|"),
        percent_encode(lang)
    );
    let v = t.get_json(&url)?;
    for id in ids {
        if let Some(label) = v
            .pointer(&format!("/entities/{id}"))
            .and_then(|e| best_label(e, lang))
        {
            out.insert(id.clone(), label);
        }
    }
    Ok(out)
}

fn search_ids(
    t: &dyn KnowledgeTransport,
    title: &str,
    surname: Option<&str>,
    lang: &str,
) -> Result<Vec<String>, LensError> {
    let mut ids: Vec<String> = Vec::new();
    let mut push = |id: &str| {
        if id.starts_with('Q') && !ids.iter().any(|x| x == id) && ids.len() < MAX_CANDIDATES {
            ids.push(id.to_string());
        }
    };
    // Full-text search finds items whose label or description has the title words and
    // the surname ("painting by Pieter Bruegel the Elder").
    let text = match surname {
        Some(s) => format!("{title} {s}"),
        None => title.to_string(),
    };
    let fulltext = format!(
        "https://www.wikidata.org/w/api.php?action=query&list=search&srsearch={}&srnamespace=0&srlimit=10&format=json",
        percent_encode(&text)
    );
    let v = t.get_json(&fulltext)?;
    if let Some(hits) = v.pointer("/query/search").and_then(Value::as_array) {
        for h in hits {
            if let Some(id) = h.get("title").and_then(Value::as_str) {
                push(id);
            }
        }
    }
    // Label search catches works the full-text ranking buries.
    let label = format!(
        "https://www.wikidata.org/w/api.php?action=wbsearchentities&search={}&language={}&uselang={}&limit=10&format=json",
        percent_encode(title),
        percent_encode(lang),
        percent_encode(lang),
    );
    let v = t.get_json(&label)?;
    if let Some(hits) = v.get("search").and_then(Value::as_array) {
        for h in hits {
            if let Some(id) = h.get("id").and_then(Value::as_str) {
                push(id);
            }
        }
    }
    Ok(ids)
}

/// Ground a candidate work (title + optional creator) against Wikidata and Wikipedia.
pub fn ground_work(
    t: &dyn KnowledgeTransport,
    title: &str,
    creator: Option<&str>,
    language: &str,
) -> Result<Option<GroundingInfo>, LensError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(LensError::InvalidInput(
            "title must not be empty for grounding".to_string(),
        ));
    }
    let lang = match language.trim() {
        "" => "en",
        l if l.len() <= 12 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => l,
        l => {
            return Err(LensError::InvalidInput(format!(
                "language must be a short code like en or de; got '{l}'"
            )))
        }
    };
    let creator = creator.map(str::trim).filter(|s| !s.is_empty());
    let surname = creator.and_then(|c| name_words(c).pop());
    let query = match creator {
        Some(c) => format!("{title} / {c}"),
        None => title.to_string(),
    };

    let ids = search_ids(t, title, surname.as_deref(), lang)?;
    if ids.is_empty() {
        return Ok(None);
    }
    let entities_url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=labels|aliases|descriptions|claims|sitelinks&languages={}|{}&format=json",
        ids.join("|"),
        percent_encode(lang),
        TITLE_LANGS.join("|")
    );
    let entities = t.get_json(&entities_url)?;

    // Title filter first, then one batched label lookup for the creators of the survivors.
    let titled: Vec<(&String, &Value, u8)> = ids
        .iter()
        .filter_map(|id| {
            let e = entities.pointer(&format!("/entities/{id}"))?;
            let score = title_names(e, lang)
                .iter()
                .map(|l| title_score(title, l))
                .max()
                .unwrap_or(0);
            (score > 0).then_some((id, e, score))
        })
        .collect();
    if titled.is_empty() {
        return Ok(None);
    }
    let mut creator_ids: Vec<String> = Vec::new();
    for (_, e, _) in &titled {
        for c in claim_ids(e, "P170").into_iter().chain(claim_ids(e, "P84")) {
            if !creator_ids.contains(&c) {
                creator_ids.push(c);
            }
        }
    }
    creator_ids.truncate(45);
    let creator_names = fetch_labels(t, &creator_ids, lang)?;

    let mut best: Option<(u32, &String, &Value, Option<String>)> = None;
    for (id, e, score) in titled {
        let is_art = claim_ids(e, "P31")
            .iter()
            .any(|c| ARTWORK_CLASSES.contains(&c.as_str()));
        let names: Vec<String> = claim_ids(e, "P170")
            .into_iter()
            .chain(claim_ids(e, "P84"))
            .filter_map(|c| creator_names.get(&c).cloned())
            .collect();
        let matched = match creator {
            Some(c) => names.iter().find(|n| creator_matches(c, n)).cloned(),
            None => None,
        };
        if creator.is_some() && matched.is_none() {
            continue;
        }
        if creator.is_none() && !is_art {
            continue;
        }
        let rank = u32::from(matched.is_some()) * 100 + u32::from(score) * 10 + u32::from(is_art);
        let shown = matched.or_else(|| names.first().cloned());
        if best.as_ref().is_none_or(|(r, ..)| rank > *r) {
            best = Some((rank, id, e, shown));
        }
    }
    let Some((_, qid, entity, creator_label)) = best else {
        return Ok(None);
    };

    let label = best_label(entity, lang).unwrap_or_else(|| title.to_string());
    let description = entity
        .pointer(&format!("/descriptions/{lang}/value"))
        .or_else(|| entity.pointer("/descriptions/en/value"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let wd_source = format!("wikidata:{qid}");
    let mut sourced_facts = Vec::new();
    let mut fact = |field: &str, value: &str, source: &str| {
        sourced_facts.push(SourcedFact {
            field: field.to_string(),
            value: value.to_string(),
            source: source.to_string(),
        });
    };
    if !description.is_empty() {
        fact("description", &description, &wd_source);
    }
    if let Some(c) = &creator_label {
        fact("creator", c, &wd_source);
    }
    let inception = first_claim_time(entity, "P571");
    if let Some(inc) = &inception {
        fact("inception", inc, &wd_source);
    }
    let collection = match claim_ids(entity, "P195").first() {
        Some(cq) => fetch_labels(t, std::slice::from_ref(cq), lang)?.remove(cq),
        None => None,
    };
    if let Some(col) = &collection {
        fact("collection", col, &wd_source);
    }

    let wiki_key = format!("{lang}wiki");
    let (sitelink, wiki_lang) = match entity
        .pointer(&format!("/sitelinks/{wiki_key}/title"))
        .and_then(Value::as_str)
    {
        Some(t) => (Some(t.to_string()), lang),
        None => (
            entity
                .pointer("/sitelinks/enwiki/title")
                .and_then(Value::as_str)
                .map(str::to_string),
            "en",
        ),
    };
    let (wikipedia_url, wikipedia_extract) = match &sitelink {
        Some(wp_title) => {
            let summary_url = format!(
                "https://{wiki_lang}.wikipedia.org/api/rest_v1/page/summary/{}",
                percent_encode(wp_title)
            );
            match t.get_json(&summary_url) {
                Ok(wp) => {
                    let page_url = wp
                        .pointer("/content_urls/desktop/page")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let extract = wp
                        .get("extract")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    if let Some(ext) = &extract {
                        fact("wikipedia_extract", ext, &format!("wikipedia:{wiki_lang}"));
                    }
                    (page_url, extract)
                }
                // The Wikidata match stands without the article summary.
                Err(_) => (None, None),
            }
        }
        None => (None, None),
    };

    Ok(Some(GroundingInfo {
        query,
        qid: qid.clone(),
        label,
        description,
        creator_confirmed: creator.is_some(),
        creator: creator_label,
        inception,
        collection,
        wikipedia_title: sitelink,
        wikipedia_url,
        wikipedia_extract,
        sourced_facts,
    }))
}

/// Ground the top candidate of an `IdentifyResult`, if present.
pub fn ground_result(
    t: &dyn KnowledgeTransport,
    result: &IdentifyResult,
    language: &str,
) -> Result<Option<GroundingInfo>, LensError> {
    let Some(top) = result.candidates.first() else {
        return Ok(None);
    };
    if top.title.trim().is_empty() {
        return Ok(None);
    }
    let creator = Some(top.creator.as_str()).filter(|c| !c.trim().is_empty());
    ground_work(t, &top.title, creator, language)
}

/// Fold a grounding outcome into the verdict.
///
/// - `None` (Wikidata has no matching work): a `likely` answer drops to `uncertain`; the
///   model probably invented or garbled the title.
/// - A creator-confirmed match whose collection is the place the visitor named lifts
///   `likely` to `identified` with basis `grounding`.
///
/// Call it only after a grounding attempt that succeeded at the network level.
pub fn apply_grounding(
    result: &mut IdentifyResult,
    grounding: Option<&GroundingInfo>,
    place: Option<&str>,
) {
    let Some(top) = result.candidates.first() else {
        return;
    };
    match grounding {
        None => {
            let by = if top.creator.trim().is_empty() {
                String::new()
            } else {
                format!(" by {}", top.creator)
            };
            result.notes.push(format!(
                "Wikidata has no artwork titled '{}'{by}; the title may be wrong",
                top.title
            ));
            if result.verdict == Verdict::Likely {
                result.verdict = Verdict::Uncertain;
            }
        }
        Some(g) => {
            let by = g.creator.as_deref().unwrap_or("an unconfirmed creator");
            result
                .notes
                .push(format!("Wikidata knows '{}' by {by} ({})", g.label, g.qid));
            let here = match (place, g.collection.as_deref()) {
                (Some(p), Some(c)) => place_matches(p, c),
                _ => false,
            };
            if here && g.creator_confirmed && result.verdict == Verdict::Likely {
                result.verdict = Verdict::Identified;
                result.basis = Basis::Grounding;
                // The "recognition only" advice no longer applies once grounding confirms it.
                result.notes.retain(|n| !n.starts_with("recognition only"));
                result.notes.push(format!(
                    "Wikidata places it in {}, where you are",
                    g.collection.as_deref().unwrap_or("this collection")
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identify::{Candidate, Certainty};
    use serde_json::json;

    /// Offline Wikidata: Ernst's Kiss (Q100) ranks first, Klimt's (Q200) second, plus a
    /// non-artwork item with the same name (Q300, a film).
    struct FakeKnowledge;

    fn entity(label: &str, class: &str, creator: Option<&str>, collection: Option<&str>) -> Value {
        let mut claims = json!({"P31": [{"mainsnak": {"datavalue": {"value": {"id": class}}}}]});
        if let (Some(o), Some(c)) = (claims.as_object_mut(), creator) {
            o.insert(
                "P170".into(),
                json!([{"mainsnak": {"datavalue": {"value": {"id": c}}}}]),
            );
        }
        if let (Some(o), Some(c)) = (claims.as_object_mut(), collection) {
            o.insert(
                "P195".into(),
                json!([{"mainsnak": {"datavalue": {"value": {"id": c}}}}]),
            );
        }
        json!({"labels": {"en": {"value": label}}, "descriptions": {"en": {"value": "test item"}}, "claims": claims, "sitelinks": {}})
    }

    impl KnowledgeTransport for FakeKnowledge {
        fn get_json(&self, url: &str) -> Result<Value, LensError> {
            if url.contains("list=search") {
                return Ok(json!({"query": {"search": [{"title": "Q100"}, {"title": "Q300"}]}}));
            }
            if url.contains("wbsearchentities") {
                return Ok(
                    json!({"search": [{"id": "Q100"}, {"id": "Q200"}, {"id": "Q300"}, {"id": "Q400"}]}),
                );
            }
            if url.contains("props=labels|aliases|descriptions|claims") {
                return Ok(json!({"entities": {
                    "Q100": entity("The Kiss", "Q3305213", Some("Q11"), None),
                    "Q400": {"labels": {"en": {"value": "Cellini Salt Cellar"}}, "aliases": {"it": [{"value": "Saliera"}]},
                             "claims": {"P31": [{"mainsnak": {"datavalue": {"value": {"id": "Q860861"}}}}],
                                        "P170": [{"mainsnak": {"datavalue": {"value": {"id": "Q44"}}}}]}},
                    "Q200": entity("The Kiss", "Q3305213", Some("Q22"), Some("Q33")),
                    "Q300": entity("The Kiss", "Q11424", None, None)
                }}));
            }
            if url.contains("props=labels") {
                return Ok(json!({"entities": {
                    "Q11": {"labels": {"en": {"value": "Max Ernst"}}},
                    "Q22": {"labels": {"en": {"value": "Gustav Klimt"}}},
                    "Q33": {"labels": {"en": {"value": "Belvedere"}}},
                    "Q44": {"labels": {"en": {"value": "Benvenuto Cellini"}}}
                }}));
            }
            Err(LensError::Offline(format!("unexpected url {url}")))
        }
    }

    fn result_with(title: &str, creator: &str) -> IdentifyResult {
        IdentifyResult {
            verdict: Verdict::Likely,
            basis: Basis::Recognition,
            candidates: vec![Candidate {
                title: title.to_string(),
                creator: creator.to_string(),
                certainty: Certainty::High,
                ..Candidate::default()
            }],
            ..IdentifyResult::default()
        }
    }

    #[test]
    fn creator_check_picks_the_right_work_not_the_first_hit() -> Result<(), LensError> {
        let g = ground_work(&FakeKnowledge, "The Kiss", Some("Gustav Klimt"), "en")?;
        let g = g.unwrap_or_default();
        assert_eq!(g.qid, "Q200");
        assert!(g.creator_confirmed);
        assert_eq!(g.creator.as_deref(), Some("Gustav Klimt"));
        assert_eq!(g.collection.as_deref(), Some("Belvedere"));
        Ok(())
    }

    #[test]
    fn without_a_creator_only_artworks_count_and_nothing_is_confirmed() -> Result<(), LensError> {
        let g = ground_work(&FakeKnowledge, "The Kiss", None, "en")?.unwrap_or_default();
        assert_ne!(g.qid, "Q300", "a film must not ground a painting");
        assert!(!g.creator_confirmed);
        Ok(())
    }

    #[test]
    fn unknown_creator_or_title_is_none() -> Result<(), LensError> {
        assert!(ground_work(&FakeKnowledge, "The Kiss", Some("Pieter de Hooch"), "en")?.is_none());
        assert!(ground_work(
            &FakeKnowledge,
            "Portrait of Klimt's Wife",
            Some("Gustav Klimt"),
            "en"
        )?
        .is_none());
        Ok(())
    }

    #[test]
    fn a_title_in_another_language_matches_through_aliases() -> Result<(), LensError> {
        let g = ground_work(&FakeKnowledge, "Saliera", Some("Benvenuto Cellini"), "en")?;
        assert_eq!(g.map(|g| g.label), Some("Cellini Salt Cellar".to_string()));
        Ok(())
    }

    #[test]
    fn name_and_title_rules() {
        assert!(creator_matches(
            "Pieter Bruegel the Elder",
            "Pieter Bruegel the Elder"
        ));
        assert!(creator_matches("Bruegel", "Pieter Bruegel the Elder"));
        assert!(!creator_matches(
            "Pieter de Hooch",
            "Pieter Bruegel the Elder"
        ));
        assert!(!creator_matches("", "Gustav Klimt"));
        assert!(creator_matches(
            "Pieter Bruegel der Aeltere",
            "Pieter Bruegel the Elder"
        ));
        assert!(creator_matches(
            "Pieter Bruegel der Ältere",
            "Pieter Bruegel the Elder"
        ));
        assert_eq!(title_score("The Kiss", "The Kiss"), 3);
        assert_eq!(title_score("Tower of Babel", "The Tower of Babel"), 2);
        assert_eq!(title_score("Portrait of Klimt's Wife", "The Kiss"), 0);
        assert!(place_matches("Oberes Belvedere, Wien", "Belvedere"));
        assert!(place_matches(
            "Kunsthistorisches Museum Wien",
            "Kunsthistorisches Museum"
        ));
        assert!(!place_matches(
            "Albertina, Wien",
            "Kunsthistorisches Museum"
        ));
    }

    #[test]
    fn no_match_downgrades_likely_and_says_why() {
        let mut r = result_with("Portrait of Klimt's Wife", "Gustav Klimt");
        apply_grounding(&mut r, None, None);
        assert_eq!(r.verdict, Verdict::Uncertain);
        assert!(r.notes.iter().any(|n| n.contains("title may be wrong")));
    }

    #[test]
    fn a_confirmed_match_in_the_visitors_museum_is_identified() -> Result<(), LensError> {
        let g = ground_work(&FakeKnowledge, "The Kiss", Some("Gustav Klimt"), "en")?;
        let mut here = result_with("The Kiss", "Gustav Klimt");
        apply_grounding(&mut here, g.as_ref(), Some("Oberes Belvedere, Wien"));
        assert_eq!(
            (here.verdict, here.basis),
            (Verdict::Identified, Basis::Grounding)
        );
        let mut noted = result_with("The Kiss", "Gustav Klimt");
        noted
            .notes
            .push("recognition only: check the label".to_string());
        apply_grounding(&mut noted, g.as_ref(), Some("Belvedere"));
        assert!(noted
            .notes
            .iter()
            .all(|n| !n.starts_with("recognition only")));
        let mut elsewhere = result_with("The Kiss", "Gustav Klimt");
        apply_grounding(&mut elsewhere, g.as_ref(), None);
        assert_eq!(elsewhere.verdict, Verdict::Likely, "no place, no upgrade");
        Ok(())
    }
}
