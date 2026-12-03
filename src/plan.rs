//! jeiA: what to widen, worked out from plain data so it can be tested: the items that belong to exactly one
//! conventional material tag, and the recipes where a tag can safely stand in for them.
//!
//! The change itself is one Sunrise recipe filter file (`replace_input`), one filter per recipe and item, each
//! naming its recipe by id. Sunrise's filter swaps every input string equal to the item, wherever it is in the
//! recipe's JSON; a recipe that also names the item where a tag can't go (an `id` or `item` field: a stack, not an
//! ingredient) is left alone, so no recipe is broken by the swap.

use mod_api::serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The conventional material families: `c:ingots/tin`, `c:dusts/copper`... (one material each).
const FAMILIES: [&str; 9] = [
    "c:ingots/",
    "c:nuggets/",
    "c:dusts/",
    "c:plates/",
    "c:gems/",
    "c:gears/",
    "c:rods/",
    "c:wires/",
    "c:raw_materials/",
];
/// Material tags with no family.
const SINGLES: [&str; 5] = ["c:rubbers", "c:rubber", "c:silicon", "c:plastics", "c:plastic"];

/// Where a recipe's JSON lists what it makes (Sunrise's recipe filters' own list).
const OUTPUT_KEYS: [&str; 4] = ["result", "results", "output", "outputs"];
/// Keys whose strings are never items (as the filters skip them).
const NOT_ITEMS: [&str; 4] = ["type", "group", "category", "neoforge:conditions"];
/// Keys whose string is one item where a tag can't go: a stack's `id`, an old `{"item": ..}`, a block or fluid.
const ONE_ITEM: [&str; 7] = ["id", "item", "block", "blocks", "fluid", "entity", "entity_type"];

/// Whether `tag` is a conventional material tag: `c:<family>/<material>` or one of the single ones.
pub(crate) fn is_material_tag(tag: &str) -> bool {
    FAMILIES
        .iter()
        .any(|f| tag.strip_prefix(f).is_some_and(|m| !m.is_empty() && !m.contains('/')))
        || SINGLES.contains(&tag)
}

/// Item -> the material tag it widens to: items in exactly one material tag, when that tag has another member.
pub(crate) fn widenable(tags: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, String> {
    let mut of: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (tag, members) in tags.iter().filter(|(t, _)| is_material_tag(t)) {
        for m in members {
            of.entry(m.as_str()).or_default().insert(tag.as_str());
        }
    }
    of.into_iter()
        .filter_map(|(item, in_tags)| {
            let [tag] = <[&str; 1]>::try_from(in_tags.into_iter().collect::<Vec<_>>()).ok()?;
            let others = tags[tag].iter().filter(|m| *m != item).collect::<BTreeSet<_>>().len();
            (others > 0).then(|| (item.to_owned(), tag.to_owned()))
        })
        .collect()
}

/// Each input string of `recipe` equal to `item`, with whether a tag may stand there. Walks the JSON as Sunrise's
/// recipe filters do: strings under an output key are outputs, `NOT_ITEMS` keys are skipped, and a `tag` key's
/// value is a tag (never the item).
fn occurrences(recipe: &Value, item: &str) -> Vec<bool> {
    fn walk(v: &Value, key: Option<&str>, item: &str, output: bool, out: &mut Vec<bool>) {
        match v {
            Value::String(s) if !output && key != Some("tag") && s == item => {
                out.push(!key.is_some_and(|k| ONE_ITEM.contains(&k)));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, key, item, output, out)),
            Value::Object(o) => {
                for (k, v) in o.iter().filter(|(k, _)| !NOT_ITEMS.contains(&k.as_str())) {
                    walk(v, Some(k), item, output || OUTPUT_KEYS.contains(&k.as_str()), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(recipe, None, item, false, &mut out);
    out
}

/// The recipe type a file's `type` (its serializer) belongs to: every `crafting_*` is `minecraft:crafting` and
/// every `smithing_*` `minecraft:smithing`, as vanilla lists them; a mod's type is its serializer's id.
pub(crate) fn recipe_type(serializer: &str) -> String {
    if serializer.starts_with("minecraft:crafting_") {
        "minecraft:crafting".to_owned()
    } else if serializer.starts_with("minecraft:smithing_") {
        "minecraft:smithing".to_owned()
    } else {
        serializer.to_owned()
    }
}

/// What a load changes: the filters, the recipe types they touch (sent to the players' clients so JEI shows the
/// wider ingredients) and how many recipes.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    pub filters: Vec<Value>,
    pub types: BTreeSet<String>,
    pub recipes: usize,
}

impl Plan {
    /// The recipe filter file (`data/<ns>/recipe_filter/<name>.json`), or None when there is nothing to widen.
    pub(crate) fn file(&self) -> Option<Vec<u8>> {
        (!self.filters.is_empty()).then(|| json!({ "filters": self.filters }).to_string().into_bytes())
    }
}

/// One `replace_input` filter per recipe and widenable item it takes, for the recipes where every place that names
/// the item can hold a tag.
pub(crate) fn plan(recipes: &[(String, Value)], widen: &BTreeMap<String, String>) -> Plan {
    let mut out = Plan::default();
    for (id, recipe) in recipes {
        let mut touched = false;
        for (item, tag) in widen {
            let at = occurrences(recipe, item);
            if at.is_empty() || at.contains(&false) {
                continue;
            }
            out.filters.push(json!({
                "id": id,
                "input": item,
                "replace_input": { "from": item, "to": format!("#{tag}") },
            }));
            touched = true;
        }
        if touched {
            out.recipes += 1;
            if let Some(t) = recipe["type"].as_str() {
                out.types.insert(recipe_type(t));
            }
        }
    }
    out
}

/// The members of `names`, from the tag files alone (`tags/item`, the winning file of each id): their own items and
/// the items of the tags they name (`#ns:tag`), `{"id": .., "required": false}` entries included. Used when the
/// game's merged tags aren't available yet; a tag two packs both add to only has the winning file's members here.
pub(crate) fn tags_from_files(files: &BTreeMap<String, Value>, names: &[String]) -> BTreeMap<String, Vec<String>> {
    fn members(files: &BTreeMap<String, Value>, tag: &str, seen: &mut BTreeSet<String>, out: &mut Vec<String>) {
        if !seen.insert(tag.to_owned()) {
            return;
        }
        let Some(file) = files.get(tag) else { return };
        for v in file["values"].as_array().into_iter().flatten() {
            let entry = v.as_str().or_else(|| v["id"].as_str()).unwrap_or("");
            match entry.strip_prefix('#') {
                Some(inner) => members(files, inner, seen, out),
                None if !entry.is_empty() && !out.iter().any(|m| m == entry) => out.push(entry.to_owned()),
                None => {}
            }
        }
    }
    names
        .iter()
        .map(|n| {
            let mut out = Vec::new();
            members(files, n, &mut BTreeSet::new(), &mut out);
            (n.clone(), out)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json::from_str;

    fn tags(list: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        list.iter()
            .map(|(t, m)| ((*t).to_owned(), m.iter().map(|s| (*s).to_owned()).collect()))
            .collect()
    }

    #[test]
    fn material_tags() {
        for t in [
            "c:ingots/tin",
            "c:nuggets/iron",
            "c:dusts/copper",
            "c:plates/steel",
            "c:gems/ruby",
            "c:rubbers",
            "c:silicon",
        ] {
            assert!(is_material_tag(t), "{t}");
        }
        for t in [
            "c:ingots",
            "c:ingots/tin/extra",
            "c:storage_blocks/tin",
            "minecraft:planks",
            "forge:ingots/tin",
            "c:tools/wrench",
        ] {
            assert!(!is_material_tag(t), "{t}");
        }
    }

    /// Only an item in exactly one material tag, which has another member, widens.
    #[test]
    fn widen_only_one_tag_with_company() {
        let t = tags(&[
            ("c:rubbers", &["moda:rubber", "modb:rubber"]),
            ("c:ingots/tin", &["moda:tin_ingot", "modb:tin_ingot"]),
            // modb's tin is also tagged as something else: ambiguous, left alone.
            ("c:ingots/tin_alloy", &["modb:tin_ingot", "modc:alloy"]),
            // Alone in its tag: nothing to widen to.
            ("c:silicon", &["ae2:silicon"]),
            // Not a material tag: doesn't count.
            ("c:ingots", &["moda:tin_ingot", "modb:tin_ingot"]),
        ]);
        let w = widenable(&t);
        assert_eq!(w.get("moda:rubber").map(String::as_str), Some("c:rubbers"));
        assert_eq!(w.get("modb:rubber").map(String::as_str), Some("c:rubbers"));
        assert_eq!(w.get("moda:tin_ingot").map(String::as_str), Some("c:ingots/tin"));
        assert_eq!(w.get("modb:tin_ingot"), None);
        assert_eq!(w.get("ae2:silicon"), None);
        assert_eq!(w.len(), 4);
    }

    /// Mod B's recipe naming its own rubber takes `#c:rubbers`; a recipe naming the rubber as a stack (`id`) or
    /// making it is left alone; the types are the recipes' types.
    #[test]
    fn recipes_take_the_tag_where_it_fits() {
        let widen: BTreeMap<String, String> = [("modb:rubber".to_owned(), "c:rubbers".to_owned())].into();
        let r = |s: &str| -> Value { from_str(s).unwrap() };
        let recipes = vec![
            (
                "modb:boots".to_owned(),
                r(
                    r#"{"type":"minecraft:crafting_shaped","pattern":["r r","r r"],"key":{"r":"modb:rubber"},"result":{"id":"modb:boots"}}"#,
                ),
            ),
            (
                "modb:press".to_owned(),
                r(
                    r#"{"type":"modb:press","ingredients":["modb:rubber",["minecraft:stick","modb:rubber"]],"result":{"id":"modb:sheet"}}"#,
                ),
            ),
            (
                "modb:stack_input".to_owned(),
                r(
                    r#"{"type":"modb:mixer","input":{"id":"modb:rubber","count":2},"extra":"modb:rubber","result":{"id":"modb:goo"}}"#,
                ),
            ),
            (
                "modb:makes_rubber".to_owned(),
                r(r#"{"type":"minecraft:smelting","ingredient":"modb:sap","result":{"id":"modb:rubber"}}"#),
            ),
            (
                "minecraft:unrelated".to_owned(),
                r(
                    r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:stick"],"result":{"id":"minecraft:torch"}}"#,
                ),
            ),
        ];
        let p = plan(&recipes, &widen);
        let ids: Vec<&str> = p.filters.iter().map(|f| f["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["modb:boots", "modb:press"]);
        assert_eq!(
            p.filters[0]["replace_input"],
            json!({"from": "modb:rubber", "to": "#c:rubbers"})
        );
        assert_eq!(p.filters[0]["input"], "modb:rubber");
        assert_eq!(p.recipes, 2);
        assert_eq!(
            p.types.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["minecraft:crafting", "modb:press"]
        );
        let file: Value = from_str(&String::from_utf8(p.file().unwrap()).unwrap()).unwrap();
        assert_eq!(file["filters"].as_array().unwrap().len(), 2);
        assert_eq!(plan(&recipes, &BTreeMap::new()).file(), None);
    }

    #[test]
    fn recipe_types_of_serializers() {
        assert_eq!(recipe_type("minecraft:crafting_shapeless"), "minecraft:crafting");
        assert_eq!(recipe_type("minecraft:smithing_transform"), "minecraft:smithing");
        assert_eq!(recipe_type("minecraft:smelting"), "minecraft:smelting");
        assert_eq!(recipe_type("ae2:inscriber"), "ae2:inscriber");
    }

    /// Tags from their files: nested tags, optional entries, and a loop that doesn't hang.
    #[test]
    fn tags_from_their_files() {
        let files: BTreeMap<String, Value> = [
            (
                "c:rubbers",
                r##"{"values":["moda:rubber","#modb:rubbers",{"id":"modc:rubber","required":false}]}"##,
            ),
            ("modb:rubbers", r##"{"values":["modb:rubber","#c:rubbers"]}"##),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), from_str(v).unwrap()))
        .collect();
        let t = tags_from_files(&files, &["c:rubbers".to_owned(), "c:missing".to_owned()]);
        assert_eq!(t["c:rubbers"], vec!["moda:rubber", "modb:rubber", "modc:rubber"]);
        assert!(t["c:missing"].is_empty());
    }
}
