//! The request models of `api.py` (`SearchRequest`, `EmbedAheadRequest`)
//! validated the way FastAPI answers them: 422 with a `detail` list whose items
//! carry `type` / `loc` / `msg` (the suite pins that shape, `test_api.py:119`).
//!
//! The rules are pydantic v2's lax mode, in field-declaration order, collecting
//! every error (FastAPI reports all of them, not the first). Coercions mirror
//! pydantic-core: numeric strings parse for ints, `"true"/"false"`-style words
//! parse for bools, ints with a fractional part do not; `extra` is pydantic's
//! default "ignore", so unknown fields are dropped, not refused.

use serde_json::{json, Value};

/// `Kind = Literal[...]` (`api.py:56`) — the engine's FileKind rawValues; the API
/// refuses anything else with a 422 because the engine would silently drop it.
pub const KINDS: [&str; 7] = [
    "screenshot",
    "image",
    "pdf",
    "doc",
    "audio",
    "video",
    "code",
];

/// pydantic's enum msg joins the values with commas and an "or" before the last.
fn enum_msg() -> String {
    let quoted: Vec<String> = KINDS.iter().map(|kind| format!("'{kind}'")).collect();
    let (head, last) = quoted.split_at(quoted.len() - 1);
    format!("Input should be {} or {}", head.join(", "), last[0])
}

fn item(kind: &str, loc: Vec<Value>, msg: &str) -> Value {
    json!({"type": kind, "loc": loc, "msg": msg})
}

fn body_is_object(body: &Value, errors: &mut Vec<Value>) -> bool {
    if !body.is_object() {
        errors.push(item(
            "model_attributes_type",
            vec![json!("body")],
            "Input should be a valid dictionary or object to extract fields from",
        ));
        return false;
    }
    true
}

pub struct SearchReq {
    pub q: String,
    pub kinds: Option<Vec<String>>,
    pub limit: i64,
    pub code: bool,
    pub meaning: bool,
    pub prefix_last: bool,
    pub person: Option<i64>,
    /// `name_only: bool = False` (#66): the "Names only" control. The daemon seam
    /// composes the typed `name:` spelling; an absent/false field is the old verb.
    pub name_only: bool,
    /// `under: list[str] | None = None` (#206/#132/#188): folder scope (narrowing,
    /// inside the server's roots); null/empty = unscoped.
    pub under: Option<Vec<String>>,
    /// `ext: list[str] | None = None`: extension allow-list; null/empty = no filter.
    pub ext: Option<Vec<String>>,
    /// `after`/`before` (round thirteen, `METADATA.md` §4): the capture-date window, validated to
    /// seconds and inclusive on both edges; `None` is the field-less verb.
    pub taken: Option<digup_services::search_service::TakenWindow>,
    /// `show_duplicates: bool = False` (B0, content dedup): answer one row per path —
    /// skip collapsing byte-identical duplicates to their representative. Absent/false is
    /// the grouped verb (the exact duplicates collapse; the representative carries `paths`).
    pub show_duplicates: bool,
}

pub struct EmbedAheadReq {
    pub q: String,
    pub code: bool,
}

/// `POST /find-like` (#162/#121, 2026-11-25): the clicked hit rides as its
/// minted `media_id` — the REST law that paths never cross the API (the client
/// sends the handle the search minted; the server resolves it via the HitCache,
/// like `preview`). Field order: media_id, kinds, limit, under, ext.
pub struct FindLikeReq {
    pub media_id: String,
    pub kinds: Option<Vec<String>>,
    pub limit: i64,
    pub under: Option<Vec<String>>,
    pub ext: Option<Vec<String>>,
    /// The Calendar window, validated edges (`METADATA.md` §4).
    pub taken: Option<digup_services::search_service::TakenWindow>,
}

/// `q: str = Field(max_length=512)` + `code: bool` — shared by both models.
fn check_q(body: &Value, errors: &mut Vec<Value>) -> Option<String> {
    match body.get("q") {
        None => {
            errors.push(item(
                "missing",
                vec![json!("body"), json!("q")],
                "Field required",
            ));
            None
        }
        Some(Value::String(text)) => {
            if text.chars().count() > 512 {
                errors.push(item(
                    "string_too_long",
                    vec![json!("body"), json!("q")],
                    "String should have at most 512 characters",
                ));
                None
            } else {
                Some(text.clone())
            }
        }
        Some(_) => {
            errors.push(item(
                "string_type",
                vec![json!("body"), json!("q")],
                "Input should be a valid string",
            ));
            None
        }
    }
}

/// `code: bool = False` (and its peers): lax bools — bools, numbers 0/1, and the
/// words pydantic-core accepts; anything else is `bool_parsing`.
fn check_bool(body: &Value, field: &str, default: bool, errors: &mut Vec<Value>) -> bool {
    match body.get(field) {
        None => default,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => match number.as_i64() {
            Some(0) => false,
            Some(1) => true,
            _ => {
                errors.push(item(
                    "bool_parsing",
                    vec![json!("body"), json!(field)],
                    "Input should be a valid boolean, unable to interpret input",
                ));
                default
            }
        },
        Some(Value::String(text)) => match text.to_ascii_lowercase().as_str() {
            "true" | "t" | "yes" | "y" | "on" | "1" => true,
            "false" | "f" | "no" | "n" | "off" | "0" => false,
            _ => {
                errors.push(item(
                    "bool_parsing",
                    vec![json!("body"), json!(field)],
                    "Input should be a valid boolean, unable to interpret input",
                ));
                default
            }
        },
        Some(_) => {
            errors.push(item(
                "bool_parsing",
                vec![json!("body"), json!(field)],
                "Input should be a valid boolean, unable to interpret input",
            ));
            default
        }
    }
}

/// `limit: int = Field(default=40, ge=1, le=100)`: ints, numeric strings, and
/// floats with no fractional part; range errors report both bounds.
fn check_limit(body: &Value, errors: &mut Vec<Value>) -> i64 {
    const DEFAULT: i64 = 40;
    let value = match body.get("limit") {
        None => return DEFAULT,
        Some(Value::Number(number)) => match number.as_i64() {
            Some(value) => value,
            None => {
                // pydantic's kind for a NUMBER with a fractional part is
                // `int_from_float` (measured against the FastAPI server);
                // the string form ("5.5") stays `int_parsing`.
                errors.push(item(
                    "int_from_float",
                    vec![json!("body"), json!("limit")],
                    "Input should be a valid integer, got a number with a fractional part",
                ));
                return DEFAULT;
            }
        },
        Some(Value::String(text)) => match text.parse::<i64>() {
            Ok(value) => value,
            Err(_) => {
                errors.push(item(
                    "int_parsing",
                    vec![json!("body"), json!("limit")],
                    "Input should be a valid integer, unable to parse string as an integer",
                ));
                return DEFAULT;
            }
        },
        Some(_) => {
            errors.push(item(
                "int_type",
                vec![json!("body"), json!("limit")],
                "Input should be a valid integer",
            ));
            return DEFAULT;
        }
    };
    if value < 1 {
        errors.push(item(
            "greater_than_equal",
            vec![json!("body"), json!("limit")],
            "Input should be greater than or equal to 1",
        ));
    } else if value > 100 {
        errors.push(item(
            "less_than_equal",
            vec![json!("body"), json!("limit")],
            "Input should be less than or equal to 100",
        ));
    }
    value
}

/// `kinds: list[Kind] | None = None` — null is "no filter". `Kind` is a
/// pydantic **Literal**, so every item that is not one of the seven strings
/// answers `literal_error` with the full set as the message — measured on the
/// FastAPI server: `"not-a-kind"` AND `3` both say `literal_error` (a Literal
/// compares inputs, it does not type-check first). Items are checked in list
/// order, each loc carrying its index (FastAPI's `loc` shape).
fn check_kinds(body: &Value, errors: &mut Vec<Value>) -> Option<Vec<String>> {
    match body.get("kinds") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut kinds = Vec::new();
            for (index, entry) in items.iter().enumerate() {
                match entry {
                    Value::String(text) if KINDS.contains(&text.as_str()) => {
                        kinds.push(text.clone())
                    }
                    _ => errors.push(item(
                        "literal_error",
                        vec![json!("body"), json!("kinds"), json!(index)],
                        &enum_msg(),
                    )),
                }
            }
            Some(kinds)
        }
        Some(_) => {
            errors.push(item(
                "list_type",
                vec![json!("body"), json!("kinds")],
                "Input should be a valid list",
            ));
            None
        }
    }
}

/// `person: int | None = Field(default=None, ge=1)` — the round-six People filter
/// (2026-11-23, the user's design): the search stays pure, the face store answers
/// which of the reply's paths carry this person's face. Same lax int rules as
/// `limit` (ints, numeric strings, lossless floats), the lower bound only; null
/// means "no filter".
/// `after` / `before` (round thirteen, 2026-12-01, `docs/implementation/METADATA.md` §4): the
/// capture-date window. `YYYY-MM-DD` names that day whole, `YYYY-MM` and `YYYY` a month and a year,
/// a bare digit string an epoch; absent/`null` is the field-less verb. A number is refused like
/// pydantic v2 refuses it for a `str` field (`string_type`) — the epoch spelling is the digits as a
/// string. The engine's own edge rules are the gate
/// (`digup_services::search_service::taken_window_edges`), and every refusal is the 422: a spelling
/// the calendar cannot name no day, and an `after` past its `before` is said naming both fields,
/// because that window holds no day at all.
fn check_taken_window(
    body: &Value,
    errors: &mut Vec<Value>,
) -> Option<digup_services::search_service::TakenWindow> {
    let mut spelled = |name: &'static str| -> Option<String> {
        match body.get(name) {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => {
                errors.push(item(
                    "string_type",
                    vec![json!("body"), json!(name)],
                    "Input should be a valid string",
                ));
                None
            }
        }
    };
    let after = spelled("after");
    let before = spelled("before");
    match digup_services::search_service::taken_window_edges(after.as_deref(), before.as_deref()) {
        Ok(window) => window,
        Err(message) => {
            // One item per field the client sent: a malformed edge names itself, and the
            // `after > before` pair puts the same words on both.
            for (name, given) in [("after", after.as_ref()), ("before", before.as_ref())] {
                if given.is_some() {
                    errors.push(item(
                        "value_error",
                        vec![json!("body"), json!(name)],
                        &format!("Value error, {message}"),
                    ));
                }
            }
            None
        }
    }
}

fn check_person(body: &Value, errors: &mut Vec<Value>) -> Option<i64> {
    let value = match body.get("person") {
        None | Some(Value::Null) => return None,
        Some(Value::Number(number)) => match number.as_i64() {
            Some(value) => value,
            None => {
                errors.push(item(
                    "int_from_float",
                    vec![json!("body"), json!("person")],
                    "Input should be a valid integer, got a number with a fractional part",
                ));
                return None;
            }
        },
        Some(Value::String(text)) => match text.parse::<i64>() {
            Ok(value) => value,
            Err(_) => {
                errors.push(item(
                    "int_parsing",
                    vec![json!("body"), json!("person")],
                    "Input should be a valid integer, unable to parse string as an integer",
                ));
                return None;
            }
        },
        Some(_) => {
            errors.push(item(
                "int_type",
                vec![json!("body"), json!("person")],
                "Input should be a valid integer",
            ));
            return None;
        }
    };
    if value < 1 {
        errors.push(item(
            "greater_than_equal",
            vec![json!("body"), json!("person")],
            "Input should be greater than or equal to 1",
        ));
        return None;
    }
    Some(value)
}

/// `under: list[str] | None = None` / `ext: list[str] | None = None`
/// (#206/#132/#188, 2026-11-25): the search scope + extension allow-list. pydantic's
/// lax `list[str>` rules: null means "no filter"; a non-list is `list_type`; a
/// non-string item is `string_type` carrying its index in the loc (the kinds
/// literal_error shape). One helper for both fields — the server relays the values
/// verbatim; the engine resolves scope canonically (realpath, worktree→main-repo)
/// and narrows ONLY inside its own roots (the searcher answers for its roots, never wider).
fn check_string_list(body: &Value, field: &str, errors: &mut Vec<Value>) -> Option<Vec<String>> {
    match body.get(field) {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut values = Vec::new();
            for (index, entry) in items.iter().enumerate() {
                match entry {
                    Value::String(text) => values.push(text.clone()),
                    _ => errors.push(item(
                        "string_type",
                        vec![json!("body"), json!(field), json!(index)],
                        "Input should be a valid string",
                    )),
                }
            }
            Some(values)
        }
        Some(_) => {
            errors.push(item(
                "list_type",
                vec![json!("body"), json!(field)],
                "Input should be a valid list",
            ));
            None
        }
    }
}

/// POST /search — the field order is `SearchRequest`'s declarations: q, kinds,
/// limit, code, meaning, prefix_last, person, name_only, under, ext (FastAPI
/// reports errors in that order).
pub fn search(body: &Value) -> Result<SearchReq, Vec<Value>> {
    let mut errors = Vec::new();
    if !body_is_object(body, &mut errors) {
        return Err(errors);
    }
    let q = check_q(body, &mut errors);
    let kinds = check_kinds(body, &mut errors);
    let limit = check_limit(body, &mut errors);
    let code = check_bool(body, "code", false, &mut errors);
    let meaning = check_bool(body, "meaning", true, &mut errors);
    let prefix_last = check_bool(body, "prefix_last", false, &mut errors);
    let person = check_person(body, &mut errors);
    let name_only = check_bool(body, "name_only", false, &mut errors);
    let under = check_string_list(body, "under", &mut errors);
    let ext = check_string_list(body, "ext", &mut errors);
    let taken = check_taken_window(body, &mut errors);
    let show_duplicates = check_bool(body, "show_duplicates", false, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(SearchReq {
        q: q.expect("no errors means q was a string"),
        kinds,
        limit,
        code,
        meaning,
        prefix_last,
        person,
        name_only,
        under,
        ext,
        taken,
        show_duplicates,
    })
}

/// POST /embed_ahead — `EmbedAheadRequest`: q (required, ≤ 512) and code.
pub fn embed_ahead(body: &Value) -> Result<EmbedAheadReq, Vec<Value>> {
    let mut errors = Vec::new();
    if !body_is_object(body, &mut errors) {
        return Err(errors);
    }
    let q = check_q(body, &mut errors);
    let code = check_bool(body, "code", false, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(EmbedAheadReq {
        q: q.expect("no errors means q was a string"),
        code,
    })
}

/// `media_id: str = Field(min_length=1, max_length=64)` — the clicked hit's
/// minted handle (12 hex chars by design; the width is pydantic-shaped slack,
/// an unknown handle is the media routes' 404, not a 422).
fn check_media_id(body: &Value, errors: &mut Vec<Value>) -> Option<String> {
    match body.get("media_id") {
        None => {
            errors.push(item(
                "missing",
                vec![json!("body"), json!("media_id")],
                "Field required",
            ));
            None
        }
        Some(Value::String(text)) => {
            let chars = text.chars().count();
            if chars < 1 {
                errors.push(item(
                    "string_too_short",
                    vec![json!("body"), json!("media_id")],
                    "String should have at least 1 character",
                ));
                None
            } else if chars > 64 {
                errors.push(item(
                    "string_too_long",
                    vec![json!("body"), json!("media_id")],
                    "String should have at most 64 characters",
                ));
                None
            } else {
                Some(text.clone())
            }
        }
        Some(_) => {
            errors.push(item(
                "string_type",
                vec![json!("body"), json!("media_id")],
                "Input should be a valid string",
            ));
            None
        }
    }
}

/// POST /find-like — `FindLikeRequest`: media_id, kinds, limit, under, ext.
pub fn find_like(body: &Value) -> Result<FindLikeReq, Vec<Value>> {
    let mut errors = Vec::new();
    if !body_is_object(body, &mut errors) {
        return Err(errors);
    }
    let media_id = check_media_id(body, &mut errors);
    let kinds = check_kinds(body, &mut errors);
    let limit = check_limit(body, &mut errors);
    let under = check_string_list(body, "under", &mut errors);
    let ext = check_string_list(body, "ext", &mut errors);
    let taken = check_taken_window(body, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(FindLikeReq {
        media_id: media_id.expect("no errors means media_id was a string"),
        kinds,
        limit,
        under,
        ext,
        taken,
    })
}

/// `pixels: int = Query(256, ge=32, le=2048)` (the preview endpoint's param):
/// query params arrive as strings, so pydantic's lax int-from-string rules
/// apply — a fractional string is `int_parsing` (a number with a fractional
/// part, `int_from_float`, is a JSON-body shape a query string cannot be).
/// The FIRST occurrence of the param wins, like FastAPI's `Query` on
/// `?pixels=1&pixels=2`.
pub fn check_pixels(value: &str) -> Result<i64, Vec<Value>> {
    let mut errors = Vec::new();
    let trimmed = value.trim();
    // The SAME Python `int(s)` rules the env knobs use (`config::py_int`, measured on CPython
    // 3.12): whitespace, sign, underscores BETWEEN digits. It trims, so `trimmed` rides both.
    let parsed: Option<i64> = match crate::config::py_int(trimmed) {
        Some(number) => Some(number),
        None => {
            // A huge integer literal is still an integer to Python (arbitrary
            // precision); it only trips the range check.
            let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                Some(i64::MAX)
            } else {
                errors.push(item(
                    "int_parsing",
                    vec![json!("query"), json!("pixels")],
                    "Input should be a valid integer, unable to parse string as an integer",
                ));
                return Err(errors);
            }
        }
    };
    let value = parsed.expect("checked above");
    if value < 32 {
        errors.push(item(
            "greater_than_equal",
            vec![json!("query"), json!("pixels")],
            "Input should be greater than or equal to 32",
        ));
    } else if value > 2048 {
        errors.push(item(
            "less_than_equal",
            vec![json!("query"), json!("pixels")],
            "Input should be less than or equal to 2048",
        ));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(value)
}

/// The `IndexRequest` body (`prune: bool = False`, extra ignored), with the
/// endpoint's `IndexRequest | None = None` shape: an empty body or `null` is
/// a plain sync, a body is validated.
pub fn index_request(body: &[u8]) -> Result<bool, Vec<Value>> {
    if body.is_empty() {
        return Ok(false);
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        vec![json!({
            "type": "json_invalid", "loc": ["body", 0], "msg": "JSON decode error"
        })]
    })?;
    if value.is_null() {
        return Ok(false);
    }
    let Some(map) = value.as_object() else {
        return Err(vec![json!({
            "type": "model_attributes_type", "loc": ["body"],
            "msg": "Input should be a valid dictionary or object to extract fields from"
        })]);
    };
    let mut errors = Vec::new();
    let prune = check_bool(&value, "prune", false, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    let _ = map;
    Ok(prune)
}

/// The `EstimateRequest` body: an empty model (extra ignored) — the body is
/// required (FastAPI: a model endpoint demands a body), any object passes.
pub fn estimate_request(body: &[u8]) -> Result<(), Vec<Value>> {
    if body.is_empty() {
        return Err(vec![json!({
            "type": "missing", "loc": ["body"], "msg": "Field required"
        })]);
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        vec![json!({
            "type": "json_invalid", "loc": ["body", 0], "msg": "JSON decode error"
        })]
    })?;
    if !value.is_object() {
        return Err(vec![json!({
            "type": "model_attributes_type", "loc": ["body"],
            "msg": "Input should be a valid dictionary or object to extract fields from"
        })]);
    }
    Ok(())
}

pub struct TargetRegisterReq {
    pub name: String,
    pub roots: Vec<String>,
    pub index: Option<String>,
    /// #196 (2026-11-25): the target's own skip lists (folders, extensions); absent
    /// means none — merged with the global env lists at scope build.
    pub exclude: Vec<String>,
    pub exclude_ext: Vec<String>,
}

/// `TargetRegister` (stage 14): `extra="forbid"` — the one model in this API
/// that REFUSES unknown fields (`extra_forbidden`), because a registration's
/// body is the application's identity, not a negotiation. Field order: name
/// (1..64 chars), roots (1..32 strings), index (str | None), exclude and
/// exclude_ext (#196, 2026-11-25: lax `list[str]`, default none — the target's
/// own skip lists, merged with the global env lists at scope build).
pub fn target_register(body: &Value) -> Result<TargetRegisterReq, Vec<Value>> {
    let mut errors = Vec::new();
    if !body_is_object(body, &mut errors) {
        return Err(errors);
    }
    let map = body.as_object().expect("checked above");
    // name: str = Field(min_length=1, max_length=64)
    let name = match map.get("name") {
        None => {
            errors.push(item(
                "missing",
                vec![json!("body"), json!("name")],
                "Field required",
            ));
            None
        }
        Some(Value::String(text)) => {
            let chars: Vec<char> = text.chars().collect();
            if chars.is_empty() {
                errors.push(item(
                    "string_too_short",
                    vec![json!("body"), json!("name")],
                    "String should have at least 1 character",
                ));
                None
            } else if chars.len() > 64 {
                errors.push(item(
                    "string_too_long",
                    vec![json!("body"), json!("name")],
                    "String should have at most 64 characters",
                ));
                None
            } else {
                Some(text.clone())
            }
        }
        Some(_) => {
            errors.push(item(
                "string_type",
                vec![json!("body"), json!("name")],
                "Input should be a valid string",
            ));
            None
        }
    };
    // roots: list[str] = Field(min_length=1, max_length=32)
    let roots = match map.get("roots") {
        None => {
            errors.push(item(
                "missing",
                vec![json!("body"), json!("roots")],
                "Field required",
            ));
            None
        }
        Some(Value::Array(items)) => {
            let mut roots = Vec::new();
            for (index, entry) in items.iter().enumerate() {
                match entry {
                    Value::String(text) => roots.push(text.clone()),
                    _ => errors.push(item(
                        "string_type",
                        vec![json!("body"), json!("roots"), json!(index)],
                        "Input should be a valid string",
                    )),
                }
            }
            if items.is_empty() {
                errors.push(item(
                    "too_short",
                    vec![json!("body"), json!("roots")],
                    // pydantic v2's exact templates: `not {actual}` — measured
                    // live against the shipped pydantic (B25, 2026-11-13).
                    "List should have at least 1 item after validation, not 0",
                ));
            } else if items.len() > 32 {
                errors.push(item(
                    "too_long",
                    vec![json!("body"), json!("roots")],
                    &format!(
                        "List should have at most 32 items after validation, not {}",
                        items.len()
                    ),
                ));
            }
            Some(roots)
        }
        Some(_) => {
            errors.push(item(
                "list_type",
                vec![json!("body"), json!("roots")],
                "Input should be a valid list",
            ));
            None
        }
    };
    // index: str | None = None
    let index = match map.get("index") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => {
            errors.push(item(
                "string_type",
                vec![json!("body"), json!("index")],
                "Input should be a valid string",
            ));
            None
        }
    };
    // exclude: list[str] = [] / exclude_ext: list[str] = [] (#196, 2026-11-25):
    // the target's own skip lists — pydantic's lax list[str] (null = none, the
    // search fields' pinned shape). Field order: name, roots, index, exclude,
    // exclude_ext.
    let exclude = check_string_list(body, "exclude", &mut errors).unwrap_or_default();
    let exclude_ext = check_string_list(body, "exclude_ext", &mut errors).unwrap_or_default();
    // extra="forbid": unknown fields are refused in the input's own order.
    for key in map.keys() {
        if key != "name"
            && key != "roots"
            && key != "index"
            && key != "exclude"
            && key != "exclude_ext"
        {
            errors.push(item(
                "extra_forbidden",
                vec![json!("body"), json!(key)],
                "Extra inputs are not permitted",
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(TargetRegisterReq {
        name: name.expect("no errors means name was a string"),
        roots: roots.expect("no errors means roots was a list"),
        index: index.flatten(),
        exclude,
        exclude_ext,
    })
}
