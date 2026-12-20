//! The little Lua the game writes in SavedVariables (tables, strings, numbers, booleans),
//! read into JSON; and the plan written back as Lua the game loads.

use serde_json::{Map, Number, Value};

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            // comments: the game writes "-- [1]" after array items
            if self.s[self.i..].starts_with(b"--") {
                if self.s[self.i..].starts_with(b"--[[") {
                    match find(&self.s[self.i..], b"]]") {
                        Some(e) => self.i += e + 2,
                        None => self.i = self.s.len(),
                    }
                } else {
                    while self.i < self.s.len() && self.s[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
                continue;
            }
            break;
        }
    }
    fn peek(&self) -> u8 {
        *self.s.get(self.i).unwrap_or(&0)
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.i))
    }
    fn ident(&mut self) -> String {
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.i]).into_owned()
    }
    fn string(&mut self) -> Result<String, String> {
        let q = self.peek();
        self.i += 1;
        let mut out = Vec::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            if c == q {
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            if c != b'\\' {
                out.push(c);
                continue;
            }
            let e = self.peek();
            self.i += 1;
            match e {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'\n' => out.push(b'\n'),
                b'0'..=b'9' => {
                    let mut v = (e - b'0') as u32;
                    for _ in 0..2 {
                        if self.peek().is_ascii_digit() {
                            v = v * 10 + (self.peek() - b'0') as u32;
                            self.i += 1;
                        }
                    }
                    out.push(v.min(255) as u8);
                }
                other => out.push(other),
            }
        }
        self.err("unfinished string")
    }
    fn number(&mut self) -> Result<Value, String> {
        let st = self.i;
        if self.peek() == b'-' {
            self.i += 1;
        }
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'.' || ((self.s[self.i] == b'-' || self.s[self.i] == b'+') && matches!(self.s[self.i - 1], b'e' | b'E'))) {
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
        if let Ok(n) = t.parse::<i64>() {
            return Ok(Value::Number(n.into()));
        }
        match t.parse::<f64>().ok().and_then(Number::from_f64) {
            Some(n) => Ok(Value::Number(n)),
            None => Ok(Value::Null), // inf, nan
        }
    }
    fn value(&mut self) -> Result<Value, String> {
        self.ws();
        match self.peek() {
            b'{' => self.table(),
            b'"' | b'\'' => Ok(Value::String(self.string()?)),
            b'-' | b'0'..=b'9' | b'.' => self.number(),
            c if c.is_ascii_alphabetic() => match self.ident().as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                "nil" => Ok(Value::Null),
                _ => self.err("unknown word"),
            },
            _ => self.err("unexpected character"),
        }
    }
    /// A table: an array when it holds only items without keys, otherwise an object (numeric keys as text)
    fn table(&mut self) -> Result<Value, String> {
        self.i += 1;
        let mut obj = Map::new();
        let mut arr = Vec::new();
        loop {
            self.ws();
            match self.peek() {
                b'}' => {
                    self.i += 1;
                    break;
                }
                0 => return self.err("unfinished table"),
                _ => {}
            }
            let key = if self.peek() == b'[' {
                self.i += 1;
                let k = self.value()?;
                self.ws();
                if self.peek() != b']' {
                    return self.err("expected ]");
                }
                self.i += 1;
                Some(match k {
                    Value::String(s) => s,
                    other => other.to_string(),
                })
            } else if self.peek().is_ascii_alphabetic() || self.peek() == b'_' {
                let save = self.i;
                let id = self.ident();
                self.ws();
                if self.peek() == b'=' && !self.s[self.i..].starts_with(b"==") {
                    Some(id)
                } else {
                    self.i = save;
                    None
                }
            } else {
                None
            };
            if let Some(k) = key {
                self.ws();
                if self.peek() != b'=' {
                    return self.err("expected =");
                }
                self.i += 1;
                let v = self.value()?;
                obj.insert(k, v);
            } else {
                arr.push(self.value()?);
            }
            self.ws();
            if matches!(self.peek(), b',' | b';') {
                self.i += 1;
            }
        }
        if obj.is_empty() {
            return Ok(Value::Array(arr));
        }
        for (n, v) in arr.into_iter().enumerate() {
            obj.insert((n + 1).to_string(), v);
        }
        Ok(Value::Object(obj))
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// The global variables of a SavedVariables file: `Name = value` lines.
pub fn globals(src: &[u8]) -> Result<Map<String, Value>, String> {
    let mut p = P { s: src, i: 0 };
    let mut out = Map::new();
    loop {
        p.ws();
        if p.i >= p.s.len() {
            return Ok(out);
        }
        let name = p.ident();
        if name.is_empty() {
            return p.err("expected a name");
        }
        p.ws();
        if p.peek() != b'=' {
            return p.err("expected =");
        }
        p.i += 1;
        let v = p.value()?;
        out.insert(name, v);
    }
}

/// A Lua string literal, safe for any text.
pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 32 => o.push_str(&format!("\\{}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(v: f64) -> String {
    if v.is_finite() {
        let s = format!("{v:.2}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
    } else {
        "0".into()
    }
}

/// One item of a plan, as the site sends it and the addon reads it. The order matters: the first kind whose fields are all
/// there wins, so a spot (which has the fields of a place too) comes before the place.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Item {
    /// one part of a quest: "t" take it, "d" do its objectives, "h" hand it in
    Part { q: u32, s: String },
    /// a whole quest
    Quest { q: u32 },
    /// a point to reach: a quest giver or any point picked on the map ("npc" or "pin")
    Spot { p: String, z: u32, c: u32, x: f64, y: f64, n: String },
    /// a zone to reach
    Place { z: u32, c: u32, x: f64, y: f64, n: String },
    /// a note of the player's, shown with the step after it
    Note { t: String },
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl Item {
    fn lua(&self) -> String {
        match self {
            Item::Part { q, s } => format!("{{q={q},s=\"{}\"}}", match s.as_str() { "t" => "t", "d" => "d", _ => "h" }),
            Item::Quest { q } => format!("{{q={q}}}"),
            Item::Spot { p, z, c, x, y, n } => {
                let p = if p == "npc" { "npc" } else { "pin" };
                format!("{{p=\"{p}\",z={z},c={c},x={},y={},n={}}}", num(*x), num(*y), quote(&cut(n, 60)))
            }
            Item::Place { z, c, x, y, n } => format!("{{z={z},c={c},x={},y={},n={}}}", num(*x), num(*y), quote(&cut(n, 60))),
            Item::Note { t } => format!("{{t={}}}", quote(&cut(t, 300))),
        }
    }
}

/// Plan.lua: what the addon follows, for every character.
pub fn plan_file(token: &str, rev: u64, at: u64, plans: &std::collections::BTreeMap<String, Vec<Item>>) -> String {
    let mut o = String::from("-- Your plan from routeto60.com, written by RouteTo60 Link. The game reads it at login and at /reload.\n");
    o.push_str(&format!("RouteTo60Plan={{v=1,token={},rev={rev},at={at},plans={{\n", quote(token)));
    for (k, items) in plans {
        let l: Vec<String> = items.iter().map(Item::lua).collect();
        o.push_str(&format!("[{}]={{{}}},\n", quote(k), l.join(",")));
    }
    o.push_str("}}\n");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_game_writes() {
        let src = br#"
RouteTo60DB = {
	["chars"] = {
		["Testa-SomeRealm"] = {
			["lvl"] = 12,
			["zx"] = 52.1,
			["name"] = "Testa \"the\" one\\",
			["done"] = "844,845",
			["fac"] = "H",
		},
	},
	["posP"] = {
		"RIGHT", -- [1]
		"RIGHT", -- [2]
		-70, -- [3]
		20.5, -- [4]
	},
	["leggero"] = true,
	["x"] = -1.5e-3,
}
RouteTo60Other = nil
"#;
        let g = globals(src).unwrap();
        let db = &g["RouteTo60DB"];
        let c = &db["chars"]["Testa-SomeRealm"];
        assert_eq!(c["lvl"], 12);
        assert_eq!(c["name"], "Testa \"the\" one\\");
        assert_eq!(db["posP"][2], -70);
        assert_eq!(db["leggero"], true);
        assert!(g["RouteTo60Other"].is_null());
    }

    #[test]
    fn writes_a_plan_lua_can_read_back() {
        let mut m = std::collections::BTreeMap::new();
        m.insert("A-B".to_string(), vec![
            Item::Quest { q: 844 },
            Item::Place { z: 17, c: 1, x: -450.25, y: 2650.0, n: "The \"Barrens\"\n]]".into() },
            Item::Spot { p: "npc".into(), z: 17, c: 1, x: -473.0, y: -2650.0, n: "Sergra".into() },
            Item::Note { t: "Buy 6 slot bags\nthen \\ go".into() },
            Item::Part { q: 845, s: "d".into() },
        ]);
        let s = plan_file("tok", 3, 99, &m);
        let g = globals(s.as_bytes()).unwrap();
        let p = &g["RouteTo60Plan"];
        assert_eq!(p["rev"], 3);
        assert_eq!(p["plans"]["A-B"][0]["q"], 844);
        assert_eq!(p["plans"]["A-B"][1]["n"], "The \"Barrens\"\n]]");
        assert_eq!(p["plans"]["A-B"][1]["x"], -450.25);
        assert_eq!(p["plans"]["A-B"][2]["p"], "npc");
        assert_eq!(p["plans"]["A-B"][2]["y"], -2650);
        assert_eq!(p["plans"]["A-B"][3]["t"], "Buy 6 slot bags\nthen \\ go");
        assert_eq!(p["plans"]["A-B"][4]["s"], "d");
    }

    #[test]
    fn reads_every_kind_of_item_from_the_site() {
        let l: Vec<Item> = serde_json::from_str(r#"[{"q":1},{"q":2,"s":"t"},{"p":"pin","z":0,"c":1,"x":1,"y":2,"n":"Point"},{"z":17,"c":1,"x":1,"y":2,"n":"B"},{"t":"hi"}]"#).unwrap();
        assert!(matches!(l[0], Item::Quest { .. }) && matches!(l[1], Item::Part { .. }) && matches!(l[2], Item::Spot { .. }) && matches!(l[3], Item::Place { .. }) && matches!(l[4], Item::Note { .. }));
    }
}
