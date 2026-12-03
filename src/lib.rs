//! jeiA: Unify Lib, the same material from any mod. A recipe that names one mod's rubber (or tin ingot, copper dust,
//! steel plate...) takes every item of that material's conventional tag (`c:rubbers`, `c:ingots/tin`), as Almost
//! Unified's ingredient unification does (written anew here, none of its code).
//!
//! How, on Sunrise's mod API (server side; the single player's integrated server included):
//! - two server reload listeners read the item tag files' names (`tags/item`) and the recipe files (`recipe`);
//! - `data_pack_files`, asked after them on every load (a world opening, `/reload`), works out which items to widen
//!   (`plan::widenable`: in exactly one material tag, with company) and in which recipes (`plan::plan`), and pushes
//!   one recipe filter file (`recipe_filter/unify_lib:widen`) whose `replace_input` swaps the item for its tag: the
//!   game's crafting, machines, recipe book and "+" then all accept any item of the tag, and check it server side;
//! - `datapack_sync` sends the touched recipe types to each player's client, so JEI's cards show the wider
//!   ingredient (it reads the recipes the client has).
//!
//! The tags' members come from the game's merged tags; when the game has none yet, from the tag files themselves.

mod plan;

use mod_api::serde_json::Value;
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The item tag files of the last load: id -> JSON (the winning file of each id).
static TAG_FILES: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
/// The recipe files of the last load: (id, JSON).
static RECIPES: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());
/// The recipe types the last load's filters touch, for `datapack_sync`.
static TYPES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The filter file's key in the load's overlay.
const FILTER: &str = "recipe_filter/unify_lib:widen";

/// Reads every file of one folder; `keep` stores them when the load applies.
struct Files(fn(Vec<(String, Value)>));

impl ServerReloadListener for Files {
    fn prepare(&self, context: &ServerReloadContext) -> Result<Box<dyn FnOnce() + Send + 'static>, ReloadResourceError> {
        let mut files = Vec::new();
        for id in context.list() {
            let Some(bytes) = context.read(id) else { continue };
            match mod_api::serde_json::from_slice::<Value>(bytes) {
                Ok(v) => files.push((id.to_string(), v)),
                Err(e) => eprintln!("[unify_lib] {id}: not JSON ({e}); skipped"),
            }
        }
        let keep = self.0;
        Ok(Box::new(move || keep(files)))
    }
}

fn keep_tags(files: Vec<(String, Value)>) {
    *TAG_FILES.lock().unwrap_or_else(|e| e.into_inner()) = files.into_iter().collect();
}

fn keep_recipes(files: Vec<(String, Value)>) {
    *RECIPES.lock().unwrap_or_else(|e| e.into_inner()) = files;
}

/// The material tags' members as the game merged them at the end of the last load (`tags_updated`): every pack's
/// and mod's files together. None until a load finished.
static LIVE: Mutex<Option<BTreeMap<String, Vec<String>>>> = Mutex::new(None);
/// What the last `data_pack_files` widened (item -> tag).
static USED: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);
/// The live tags widen differently from what this load used: `/reload` once, at the next server tick.
static RELOAD: AtomicBool = AtomicBool::new(false);
/// One line about the last load, for `/unify`.
static STATUS: Mutex<String> = Mutex::new(String::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The material tags' members from the game's merged tags, or (none yet) from the tag files. `item_id` names
/// an item key (a server host's and a reload context's lookups differ in shape).
fn material_tags<'h>(
    tags: &dyn Tags,
    item_id: impl Fn(ItemKey) -> Option<&'h str>,
) -> (BTreeMap<String, Vec<String>>, &'static str) {
    let files = lock(&TAG_FILES).clone();
    let names: Vec<String> = files.keys().filter(|n| plan::is_material_tag(n)).cloned().collect();
    let mut out = BTreeMap::new();
    for name in &names {
        let Ok(id) = Identifier::parse(name) else { continue };
        match tags.key(&id).map(|k| tags.items(k)) {
            Some(TagMembers::Members(items)) => {
                let ids = items.into_iter().filter_map(|k| item_id(k).map(str::to_owned));
                out.insert(name.clone(), ids.collect());
            }
            // Missing, not ready yet, or a name the runtime could not hold: the files, as before.
            _ => return (plan::tags_from_files(&files, &names), "tag files"),
        }
    }
    (out, "game tags")
}

#[derive(Default)]
struct Mod;

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn add_server_reload_listeners(&self, _context: &dyn ReloadContext, event: &mut AddServerReloadListenersEvent<'_>) {
        for (name, folder, keep) in [
            (
                "unify_lib:item_tags",
                "tags/item",
                keep_tags as fn(Vec<(String, Value)>),
            ),
            ("unify_lib:recipes", "recipe", keep_recipes),
        ] {
            let (Ok(id), Ok(conv)) = (Identifier::parse(name), FileToIdConverter::json(folder)) else {
                continue;
            };
            if let Err(e) = event.listeners.add_listener(id, conv, Arc::new(Files(keep))) {
                eprintln!("[unify_lib] {folder} not read: {e:?}");
            }
        }
    }

    /// Every load, after the listeners: the filter file widening this load's recipes. The tags are the last
    /// load's merged ones when there are any: during a load the game's tags are still the previous load's (on a
    /// world's first open, the content's only, without the native mods' `data/` tags), so `tags_updated` checks
    /// the result against the new tags and reloads once when they widen differently.
    fn data_pack_files(&self, host: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        let live = lock(&LIVE).clone();
        let (tags, from) = match live {
            Some(t) => (t, "last load's merged tags"),
            None => {
                let host: &dyn ServerHost = &*host;
                material_tags(host.tags(), |k| k.id(host))
            }
        };
        let widen = plan::widenable(&tags);
        let recipes = lock(&RECIPES).clone();
        let p = plan::plan(&recipes, &widen);
        *lock(&STATUS) = format!(
            "[unify_lib] {} material tags ({from}), {} items widen, {} filters in {} recipes of {} read, types {:?}",
            tags.len(),
            widen.len(),
            p.filters.len(),
            p.recipes,
            recipes.len(),
            p.types
        );
        *lock(&TYPES) = p.types.iter().cloned().collect();
        *lock(&USED) = Some(widen);
        if let Some(file) = p.file() {
            event.files.push((FILTER.to_owned(), file));
        }
    }

    /// The load is done and the game's tags merged: kept for the next load, and a `/reload` asked for when they
    /// widen differently from what this load used (a world's first open).
    fn tags_updated(&self, context: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        let TagsUpdateCause::ServerDataLoad { .. } = event.cause else {
            return;
        };
        let (tags, _) = material_tags(context.tags(), |k| context.item_key_id(k));
        let widen = plan::widenable(&tags);
        let differs = lock(&USED).as_ref() != Some(&widen);
        *lock(&LIVE) = Some(tags);
        if differs {
            RELOAD.store(true, Ordering::SeqCst);
        }
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _event: &mut ServerTickEvent<'_>) {
        if RELOAD.swap(false, Ordering::SeqCst) {
            let ok = host.commands().run_command("reload");
            lock(&STATUS).push_str(&format!(" (reloaded for the merged tags: {ok})"));
        }
    }

    fn server_stopped(&self, _host: &mut dyn ServerHost, _event: &mut ServerStoppedEvent) {
        *lock(&LIVE) = None;
        *lock(&USED) = None;
        RELOAD.store(false, Ordering::SeqCst);
    }

    /// The touched recipe types go to each player's client: JEI there draws the server's (wider) recipes.
    fn datapack_sync(&self, _host: &mut dyn ServerHost, event: &mut DatapackSyncEvent<'_>) {
        for t in lock(&TYPES).iter() {
            if !event.recipe_types.contains(t) {
                event.recipe_types.push(t.clone());
            }
        }
    }

    fn register_client_commands(&self, _host: &mut dyn ClientHost, event: &mut RegisterClientCommandsEvent<'_>) {
        event.commands.push(Command::new("unify"));
    }

    /// `/unify`: what the last load widened (single player, where the server is the window's own).
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        if event.command.trim_start_matches('/').trim() != "unify" {
            return Flow::Continue;
        }
        let line = lock(&STATUS).clone();
        let line = if line.is_empty() {
            "[unify_lib] no load seen in this process (a remote server?)".to_owned()
        } else {
            line
        };
        let _ = host.chat_line(Text::literal(line));
        Flow::Cancel
    }
}
