# Parity audit: Unify Lib

Audited 2026-12-05. Original: Almost Unified (AlmostReliable); the code states it is written anew, none of its code.

**Parity: 11% (2 of 19 rows are Same).**

Same 2, Differs 3, Missing 11, Engine-blocked 0, Untested 3.

Parity is the number of Same rows divided by all rows, rounded to a whole number. A row without test or in-game evidence is Untested and does not count as Same.

"Same" rows have unit tests in plan.rs (not re-run for this audit). Nothing was run in game for this audit.

| Area | Feature | Status | Notes |
|---|---|---|---|
| Recipes | Replace a recipe's input item with its material tag so any mod's item matches | Differs | Widens only items that sit in exactly one material tag, with company; Almost Unified uses configurable priorities instead. |
| Recipes | Walk every recipe JSON (shaped, shapeless, smelting, modded types) and swap inputs | Same | Unit test: recipes take the tag where it fits; outputs and non-item keys are skipped. |
| Recipes | Recognise conventional material tags (c:ingots/tin, c:rubbers ...) | Same | Unit test. |
| Recipes | Replace a recipe's outputs with the preferred item | Missing | Not implemented. |
| Recipes | Mod priority list choosing the unified item | Missing | Not implemented. |
| Recipes | Ignore lists for mods, recipes and recipe types | Missing | Not implemented. |
| Recipes | Per-recipe-type overrides | Missing | Not implemented. |
| Recipes | Reload (/reload) and world open rebuild the widening | Untested | Described in the code; not run in game. |
| Tags | Unify tag contents across mods (tag inheritance) | Missing | Not implemented. |
| Tags | Configurable list of unified tags or material patterns | Differs | A fixed set: rubbers, ingots, nuggets, dusts, plates, gems. |
| Tags | Stone strata for ores | Missing | Not implemented. |
| Loot | Unify loot table drops | Missing | Not implemented. |
| Display | Hide the replaced items in recipe viewers | Missing | Not implemented. |
| Display | Recipe viewer shows the widened ingredient (recipes synced to clients) | Untested | Designed through datapack_sync; not verified in game. |
| Gameplay | Crafting, machines, recipe book and "+" accept any item of the tag, checked on the server | Untested | Designed; not verified in game. |
| Config | Config file | Missing | None: the mod is on while present. |
| Commands | Almost Unified's commands (reports, reload) | Differs | Only a client command /unify that prints the last load's status, in single player. |
| Integration | KubeJS, CraftTweaker and other script integrations | Missing | Not implemented. |
| Build | Builds and runs on Sunrise Dev 814d486 | Missing | The manifest is still pinned to the Nightly of 2026-11-16 (2d81263); not rebased. |
