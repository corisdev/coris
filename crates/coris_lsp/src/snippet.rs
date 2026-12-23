//! Snippets: the text a completion inserts and the places Tab visits in it
//! (`specs/075-lsp-code-edits`, research R14, data-model.md).

use std::ops::Range;

use crate::document::Edit;

/// More than this is not a snippet anyone wrote: how deep places nest, how
/// long the text is, and how many parts it takes to write it.
const MAX_DEPTH: usize = 16;
const MAX_TEXT: usize = 64 * 1024;
const MAX_PARTS: usize = 10_000;

/// The text to insert, and its places in the order Tab visits them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// The one numbered 0 is last and always there.
    pub stops: Vec<Stop>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub number: u32,
    /// In the snippet's text; several are typed in at once.
    pub ranges: Vec<Range<usize>>,
}

enum Part {
    Text(String),
    /// A place, with its own text when it has one.
    Stop(u32, Option<Vec<Part>>),
    /// A variable, which Coris does not know: its default, or nothing.
    Default(Vec<Part>),
}

/// `None`: `source` is not a valid snippet; insert it as it is. `indent` is
/// put on every line after the first.
pub fn parse(source: &str, indent: &str) -> Option<Snippet> {
    let mut parser = Parser { rest: source };
    let parts = parser.parts(false, 0)?;
    let mut out = Writer {
        text: String::new(),
        indent,
        defaults: Vec::new(),
        stops: Vec::new(),
        parts: 0,
    };
    collect_defaults(&parts, &mut out.defaults);
    out.write(&parts, true, &mut Vec::new())?;
    let mut stops = out.stops;
    if !stops.iter().any(|s| s.number == 0) {
        stops.push(Stop {
            number: 0,
            ranges: vec![Range {
                start: out.text.len(),
                end: out.text.len(),
            }],
        });
    }
    stops.sort_by_key(|s| (s.number == 0, s.number));
    Some(Snippet {
        text: out.text,
        stops,
    })
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.rest.starts_with(c);
        if found {
            self.next();
        }
        found
    }

    fn take(&mut self, is: impl Fn(char) -> bool) -> String {
        let end = self.rest.find(|c| !is(c)).unwrap_or(self.rest.len());
        let (taken, rest) = self.rest.split_at(end);
        self.rest = rest;
        taken.to_owned()
    }

    /// Up to the end, or past the brace that closes what is `inside` one.
    fn parts(&mut self, inside: bool, depth: usize) -> Option<Vec<Part>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let (mut parts, mut text) = (Vec::new(), String::new());
        loop {
            match self.next() {
                None if inside => return None,
                None => break,
                Some('}') if inside => break,
                Some('\\') => match self.rest.chars().next() {
                    Some(c @ ('$' | '}' | '\\')) => {
                        self.next();
                        text.push(c);
                    }
                    _ => text.push('\\'),
                },
                Some('$') => match self.place(depth)? {
                    Some(part) => {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                        parts.push(part);
                    }
                    None => text.push('$'),
                },
                Some(c) => text.push(c),
            }
        }
        parts.push(Part::Text(text));
        Some(parts)
    }

    /// What follows a `$`; `Some(None)` when it is only a dollar sign.
    fn place(&mut self, depth: usize) -> Option<Option<Part>> {
        let name = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let braces = self.eat('{');
        let digits = self.take(|c| c.is_ascii_digit());
        if !digits.is_empty() {
            let number = digits.parse().ok()?;
            if !braces || self.eat('}') {
                return Some(Some(Part::Stop(number, None)));
            }
            if self.eat(':') {
                let inner = self.parts(true, depth + 1)?;
                return Some(Some(Part::Stop(number, Some(inner))));
            }
            if self.eat('|') {
                let first = Part::Text(self.first_choice()?);
                return Some(Some(Part::Stop(number, Some(vec![first]))));
            }
            if self.eat('/') {
                self.skip_transform()?;
                return Some(Some(Part::Stop(number, None)));
            }
            return None;
        }
        let variable = self.take(name);
        if variable.is_empty() {
            // `${` begins something that is not there.
            return if braces { None } else { Some(None) };
        }
        if !braces || self.eat('}') {
            return Some(Some(Part::Default(Vec::new())));
        }
        if self.eat(':') {
            return Some(Some(Part::Default(self.parts(true, depth + 1)?)));
        }
        if self.eat('/') {
            self.skip_transform()?;
            return Some(Some(Part::Default(Vec::new())));
        }
        None
    }

    /// The first of `a,b|}`, whose `${1|` was read.
    fn first_choice(&mut self) -> Option<String> {
        let (mut first, mut past) = (String::new(), false);
        loop {
            let c = match self.next()? {
                '\\' => match self.next()? {
                    c @ (',' | '|' | '\\') => c,
                    c => {
                        if !past {
                            first.push('\\');
                        }
                        c
                    }
                },
                '|' => return self.eat('}').then_some(first),
                ',' => {
                    past = true;
                    continue;
                }
                c => c,
            };
            if !past {
                first.push(c);
            }
        }
    }

    /// Past the brace that closes a transform, which is left out.
    fn skip_transform(&mut self) -> Option<()> {
        let mut open = 1;
        while open > 0 {
            match self.next()? {
                '\\' => {
                    self.next()?;
                }
                '{' => open += 1,
                '}' => open -= 1,
                _ => {}
            }
        }
        Some(())
    }
}

/// The text of each number, from the first place that has one.
fn collect_defaults<'a>(parts: &'a [Part], defaults: &mut Vec<(u32, &'a [Part])>) {
    for part in parts {
        match part {
            Part::Stop(number, Some(inner)) => {
                if !defaults.iter().any(|(n, _)| n == number) {
                    defaults.push((*number, inner));
                }
                collect_defaults(inner, defaults);
            }
            Part::Default(inner) => collect_defaults(inner, defaults),
            Part::Text(_) | Part::Stop(_, None) => {}
        }
    }
}

struct Writer<'a> {
    text: String,
    indent: &'a str,
    defaults: Vec<(u32, &'a [Part])>,
    stops: Vec<Stop>,
    parts: usize,
}

impl<'a> Writer<'a> {
    /// `places`: note where the stops are; not in a text that is repeated.
    /// `open` are the numbers being written, so that none is in itself.
    fn write(&mut self, parts: &'a [Part], places: bool, open: &mut Vec<u32>) -> Option<()> {
        for part in parts {
            self.parts += 1;
            if self.parts > MAX_PARTS || self.text.len() > MAX_TEXT {
                return None;
            }
            match part {
                Part::Text(text) => {
                    for c in text.chars().filter(|c| *c != '\r') {
                        self.text.push(c);
                        if c == '\n' {
                            self.text.push_str(self.indent);
                        }
                    }
                }
                Part::Default(inner) => self.write(inner, places, open)?,
                Part::Stop(number, inner) => {
                    let start = self.text.len();
                    if !open.contains(number) {
                        open.push(*number);
                        match inner {
                            Some(inner) => self.write(inner, places, open)?,
                            None => {
                                let text = self.defaults.iter().find(|(n, _)| n == number);
                                if let Some((_, text)) = text.copied() {
                                    self.write(text, false, open)?;
                                }
                            }
                        }
                        open.pop();
                    }
                    if places {
                        let range = start..self.text.len();
                        match self.stops.iter_mut().find(|s| s.number == *number) {
                            Some(stop) => stop.ranges.push(range),
                            None => self.stops.push(Stop {
                                number: *number,
                                ranges: vec![range],
                            }),
                        }
                    }
                }
            }
        }
        Some(())
    }
}

/// The places of an inserted snippet that Tab goes through, as ranges of the
/// document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placeholders {
    /// Never empty; the end is last.
    stops: Vec<Vec<Range<usize>>>,
    active: usize,
    /// The set to go on with after this one.
    outer: Option<Box<Placeholders>>,
}

impl Placeholders {
    /// `snippet` was inserted at `at`; its first place is active. `None` when
    /// there is nothing to visit but the end: a set that is active then stays
    /// as it is.
    pub fn new(snippet: &Snippet, at: usize) -> Option<Self> {
        let stops = snippet.stops.iter().map(|stop| {
            let ranges = stop.ranges.iter();
            ranges.map(|r| at + r.start..at + r.end).collect()
        });
        let stops: Vec<_> = stops.collect();
        (stops.len() > 1).then_some(Self {
            stops,
            active: 0,
            outer: None,
        })
    }

    /// `inner` becomes active, and this set goes on after it.
    pub fn nest(self, mut inner: Self) -> Self {
        inner.outer = Some(Box::new(self));
        inner
    }

    /// Follows edits made one after the other. `false`: one cut across a
    /// place, and the set has ended.
    pub fn edited(&mut self, edits: &[Edit]) -> bool {
        if !edits.iter().all(|edit| self.follow(edit)) {
            return false;
        }
        if self.outer.as_mut().is_some_and(|o| !o.edited(edits)) {
            self.outer = None;
        }
        true
    }

    fn follow(&mut self, edit: &Edit) -> bool {
        let Range { start, end } = edit.range;
        let by = |at: usize| at - (end - start) + edit.text.len();
        let typed = self.stops[self.active]
            .iter()
            .position(|p| p.start <= start && end <= p.end)
            .map(|ix| (ix, self.stops[self.active][ix].clone()));
        let last = self.stops.len() - 1;
        for (stop, places) in self.stops.iter_mut().enumerate() {
            let mut kept = Vec::with_capacity(places.len());
            for (ix, place) in places.iter().enumerate() {
                let moved = by(place.start.max(end))..by(place.end.max(end));
                let cut = place.end > start && place.start < end;
                let Some((typed_ix, typed)) = &typed else {
                    match (place.start >= end, cut) {
                        (true, _) => kept.push(moved),
                        (_, true) => return false,
                        _ => kept.push(place.clone()),
                    }
                    continue;
                };
                // Of places at one spot, the one visited later is behind, or
                // inside.
                let later = stop > self.active;
                let empty = typed.is_empty() && place.is_empty();
                if stop == self.active && ix == *typed_ix {
                    kept.push(place.start..by(place.end));
                } else if place.start >= typed.end && (later || !empty) {
                    kept.push(moved);
                } else if place.end <= typed.start {
                    kept.push(place.clone());
                } else if place.start <= typed.start
                    && typed.end <= place.end
                    && (place != typed || !later)
                {
                    kept.push(place.start..by(place.end));
                } else if place.start >= end {
                    kept.push(moved);
                } else if !cut && place.end <= start {
                    kept.push(place.clone());
                } else if stop == last {
                    // The end is always there.
                    kept.push(by(end)..by(end));
                }
            }
            *places = kept;
        }
        let before = self.stops[..self.active].iter();
        self.active -= before.filter(|places| places.is_empty()).count();
        self.stops.retain(|places| !places.is_empty());
        true
    }

    /// The cursors moved. `false`: one is outside every place, or at the end,
    /// and the set has ended.
    pub fn moved(&mut self, cursors: &[Range<usize>]) -> bool {
        let holds = |places: &[Range<usize>]| {
            cursors.iter().all(|c| {
                let mut places = places.iter();
                places.any(|p| p.start <= c.start && c.end <= p.end)
            })
        };
        if holds(&self.stops[self.active]) {
            return true;
        }
        let last = self.stops.len() - 1;
        match self.stops[..last].iter().position(|places| holds(places)) {
            Some(stop) => {
                self.active = stop;
                true
            }
            None => false,
        }
    }

    /// Where to go with Tab, or Shift Tab, which stays on the first place.
    /// `false`: that was the end, and there is no place left to visit.
    pub fn step(&mut self, forward: bool) -> (Vec<Range<usize>>, bool) {
        if forward {
            self.active += 1;
        } else {
            self.active = self.active.saturating_sub(1);
        }
        let places = self.stops[self.active.min(self.stops.len() - 1)].clone();
        if self.active + 1 < self.stops.len() {
            return (places, true);
        }
        match self.outer.take() {
            Some(outer) => {
                *self = *outer;
                (places, true)
            }
            None => (places, false),
        }
    }

    /// The places being typed in.
    pub fn active(&self) -> &[Range<usize>] {
        &self.stops[self.active]
    }

    /// The places still to come, without the end.
    pub fn waiting(&self) -> impl Iterator<Item = &Range<usize>> {
        let last = self.stops.len() - 1;
        let stops = self.stops[..last].iter().enumerate();
        let others = stops.filter(|(ix, _)| *ix != self.active);
        others.flat_map(|(_, places)| places)
    }
}

#[cfg(test)]
// Places are lists of ranges, often of one.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    /// `source` gives `text`, and each stop these texts at its places.
    fn is(source: &str, text: &str, stops: &[(u32, &[&str])]) {
        let snippet = parse(source, "    ").unwrap_or_else(|| panic!("{source} does not parse"));
        assert_eq!(snippet.text, text, "{source}");
        let got = snippet.stops.iter().map(|s| {
            let texts = s.ranges.iter().map(|r| &snippet.text[r.clone()]);
            (s.number, texts.collect::<Vec<_>>())
        });
        let stops = stops.iter().map(|(n, t)| (*n, t.to_vec()));
        assert_eq!(
            got.collect::<Vec<_>>(),
            stops.collect::<Vec<_>>(),
            "{source}"
        );
    }

    #[test]
    fn stops_come_in_the_order_tab_visits_them() {
        is("plain", "plain", &[(0, &[""])]);
        is("foo($0)", "foo()", &[(0, &[""])]);
        is(
            "refund(${2:amount}, ${1:order})$0;",
            "refund(amount, order);",
            &[(1, &["order"]), (2, &["amount"]), (0, &[""])],
        );
        let snippet = parse("a($1)", "").unwrap();
        assert_eq!(snippet.stops[1].ranges, [3..3], "without $0 it is the end");
        is(
            "${1:a ${2:b}}",
            "a b",
            &[(1, &["a b"]), (2, &["b"]), (0, &[""])],
        );
    }

    #[test]
    fn one_number_in_several_places_has_one_text() {
        is(
            "$1 = ${1:x}; $1$0",
            "x = x; x",
            &[(1, &["x", "x", "x"]), (0, &[""])],
        );
        // The places in a text that is repeated are visited once.
        is(
            "${1:a ${2:b}} $1",
            "a b a b",
            &[(1, &["a b", "a b"]), (2, &["b"]), (0, &[""])],
        );
        is("${1:$1}", "", &[(1, &["", ""]), (0, &[""])]);
        is(
            "${1:$2}${2:$1}",
            "",
            &[(1, &["", ""]), (2, &["", ""]), (0, &[""])],
        );
    }

    #[test]
    fn choices_and_variables_become_text() {
        is(
            "${1|pub,pub(crate)|} x",
            "pub x",
            &[(1, &["pub"]), (0, &[""])],
        );
        is(r"${1|a\,b\|c,d|}", "a,b|c", &[(1, &["a,b|c"]), (0, &[""])]);
        is("$TM_FILENAME!", "!", &[(0, &[""])]);
        is("${TM_FILENAME}!", "!", &[(0, &[""])]);
        is("${name:none $1}!", "none !", &[(1, &[""]), (0, &[""])]);
        is(r"${name/(.*)\}/${1:/upcase}/g}!", "!", &[(0, &[""])]);
        is("${1/(.*)/$1/}!", "!", &[(1, &[""]), (0, &[""])]);
    }

    #[test]
    fn escapes_and_lone_signs_are_text() {
        is(r"cost \$5 \} \\ \n", r"cost $5 } \ \n", &[(0, &[""])]);
        is("a$ {b} $", "a$ {b} $", &[(0, &[""])]);
        is(r"${1:a\}b}", "a}b", &[(1, &["a}b"]), (0, &[""])]);
        is("é${1:ü}é", "éüé", &[(1, &["ü"]), (0, &[""])]);
    }

    #[test]
    fn later_lines_get_the_indent() {
        is(
            "fn ${1:f}() {\r\n\t$0\n}",
            "fn f() {\n    \t\n    }",
            &[(1, &["f"]), (0, &[""])],
        );
        is("${1:a\nb}", "a\n    b", &[(1, &["a\n    b"]), (0, &[""])]);
    }

    #[test]
    fn what_is_not_a_snippet_is_refused() {
        for source in [
            "${1:a", "${", "${1", "${1|a,b", "${1|a|x}", "${-}", "${1-}", "${x",
        ] {
            assert_eq!(parse(source, ""), None, "{source}");
        }
        assert_eq!(parse("$99999999999", ""), None);
        assert_eq!(parse(&"${1:".repeat(100_000), ""), None);
        // Each number holds the next one many times.
        let level = |n: usize| format!("${{{n}:{}}}", format!("${}", n + 1).repeat(50));
        let bomb: String = (1..16).map(level).collect();
        assert_eq!(parse(&bomb, ""), None);
    }

    /// `refund(order, amount)` at 10, with `order` active.
    fn refund() -> Placeholders {
        let snippet = parse("refund(${1:order}, ${2:amount})", "").unwrap();
        Placeholders::new(&snippet, 10).unwrap()
    }

    fn edit(range: Range<usize>, text: &str) -> Edit {
        Edit {
            range,
            text: text.into(),
        }
    }

    fn waiting(set: &Placeholders) -> Vec<Range<usize>> {
        set.waiting().cloned().collect()
    }

    #[test]
    fn an_item_with_stops_starts_at_the_first() {
        let set = refund();
        assert_eq!(set.active(), [17..22]);
        assert_eq!(waiting(&set), [24..30]);
        for source in ["refund", "refund($0)"] {
            assert_eq!(Placeholders::new(&parse(source, "").unwrap(), 0), None);
        }
    }

    #[test]
    fn tab_goes_on_and_shift_tab_back() {
        let mut set = refund();
        assert_eq!(set.step(false), (vec![17..22], true), "stays on the first");
        assert_eq!(set.step(true), (vec![24..30], true));
        assert_eq!(waiting(&set), [17..22]);
        assert_eq!(set.step(false), (vec![17..22], true));
        set.step(true);
        assert_eq!(set.step(true), (vec![31..31], false), "the end");
    }

    #[test]
    fn typing_in_a_place_grows_it_and_moves_the_others() {
        let mut set = refund();
        // Over the selected text, then one more letter.
        assert!(set.edited(&[edit(17..22, "a")]));
        assert!(set.edited(&[edit(18..18, "b")]));
        assert_eq!(set.active(), [17..19]);
        assert_eq!(waiting(&set), [21..27]);
        assert!(set.edited(&[edit(17..19, "")]));
        assert_eq!(set.active(), [17..17]);
        // Above, as an import: everything moves.
        assert!(set.edited(&[edit(0..0, "use a;\n")]));
        assert_eq!(set.active(), [24..24]);
        assert_eq!(waiting(&set), [26..32]);
        // Behind: nothing does.
        assert!(set.edited(&[edit(40..41, "")]));
        assert_eq!(set.active(), [24..24]);
    }

    #[test]
    fn empty_places_beside_each_other_stay_in_order() {
        let snippet = parse("$1$2$0", "").unwrap();
        let mut set = Placeholders::new(&snippet, 0).unwrap();
        assert!(set.edited(&[edit(0..0, "a")]));
        assert_eq!((set.active(), waiting(&set)), (&[0..1][..], vec![1..1]));
        assert!(set.edited(&[edit(1..1, "b")]));
        assert_eq!((set.active(), waiting(&set)), (&[0..2][..], vec![2..2]));
        set.step(true);
        assert!(set.edited(&[edit(2..2, "c")]));
        assert_eq!((set.active(), waiting(&set)), (&[2..3][..], vec![0..2]));
    }

    #[test]
    fn linked_places_grow_together() {
        let snippet = parse("${1:x} + ${1:x} = ${2:y}", "").unwrap();
        let mut set = Placeholders::new(&snippet, 0).unwrap();
        assert_eq!(set.active(), [0..1, 4..5]);
        // The editor makes one edit for each cursor, the last one first.
        assert!(set.edited(&[edit(4..5, "ab"), edit(0..1, "ab")]));
        assert_eq!(set.active(), [0..2, 5..7]);
        assert_eq!(waiting(&set), [10..11]);
        assert!(set.moved(&[2..2, 7..7]));
    }

    #[test]
    fn an_edit_across_a_place_ends_the_set() {
        assert!(!refund().edited(&[edit(15..19, "")]));
        assert!(!refund().edited(&[edit(20..26, "")]));
        // Undo of the insertion.
        assert!(!refund().edited(&[edit(10..31, "ref")]));
    }

    #[test]
    fn a_place_in_a_replaced_one_goes() {
        let snippet = parse("f(${1:a ${2:b}}, ${3:c})", "").unwrap();
        let mut set = Placeholders::new(&snippet, 0).unwrap();
        assert_eq!(set.active(), [2..5]);
        let mut inner = set.clone();
        inner.step(true);
        assert!(inner.edited(&[edit(4..5, "long")]));
        assert_eq!(inner.active(), [4..8]);
        assert_eq!(waiting(&inner), [2..8, 10..11]);
        assert!(set.edited(&[edit(2..5, "x")]));
        assert_eq!(set.active(), [2..3]);
        assert_eq!(waiting(&set), [5..6]);
    }

    #[test]
    fn a_cursor_outside_ends_the_set() {
        let mut set = refund();
        assert!(set.moved(&[18..20]));
        assert!(set.moved(&[22..22]));
        assert!(!set.clone().moved(&[23..23]));
        assert!(!set.clone().moved(&[18..25]));
        assert!(!set.clone().moved(&[31..31]), "the end");
        // Into another place: Tab goes on from there.
        assert!(set.moved(&[25..25]));
        assert_eq!(set.step(true), (vec![31..31], false));
    }

    #[test]
    fn a_set_in_a_place_ends_and_the_outer_goes_on() {
        let mut outer = refund();
        // `get(${1:id})` was accepted over `order`.
        assert!(outer.edited(&[edit(17..22, "get(id)")]));
        let inner = parse("get(${1:id})", "").unwrap();
        let mut set = outer.nest(Placeholders::new(&inner, 17).unwrap());
        assert_eq!(set.active(), [21..23]);
        assert!(set.edited(&[edit(21..23, "order")]));
        assert_eq!(set.step(true), (vec![27..27], true));
        assert_eq!(set.active(), [17..27]);
        assert_eq!(set.step(true), (vec![29..35], true));
        assert_eq!(set.step(true), (vec![36..36], false));
    }

    #[test]
    fn a_plain_item_in_a_place_leaves_the_set_active() {
        let mut set = refund();
        assert!(set.edited(&[edit(17..22, "order_id()")]));
        let ended = parse("order_id($0)", "").unwrap();
        assert_eq!(Placeholders::new(&ended, 17), None);
        assert!(set.moved(&[26..26]), "at its $0");
        assert_eq!(set.active(), [17..27]);
        assert_eq!(set.step(true), (vec![29..35], true));
    }
}
