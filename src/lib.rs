//! For SolidCraft plugins that make Carvepath toolpaths ("add-ons"): run Carvepath's toolpath
//! forms from inside the add-on's own run, as the forms' OK would, so each toolpath is one
//! like Carvepath makes itself: drawn, timed, and editable or redrawable from its Toolpaths panel.
//!
//! What SolidCraft allows, and how this crate deals with it:
//!
//! - **`plugin.run` takes an installed plugin only by its folder's full path**, and no command a
//!   plugin may run reports that path. So the add-on asks for a read-only folder named
//!   [`PLUGINS_GRANT`], granted SolidCraft's plugins folder when it is installed, and
//!   [`Carvepath::locate`] reads that folder's path from `plugin.grants` (a build may name
//!   Carvepath's folder instead). Without either, [`Carvepath::unavailable`] says why.
//! - **Carvepath's approval hash changes with every Carvepath update.** It is asked for on each
//!   run with `plugin.tools` ([`Carvepath::approval`]), which answers an empty list, not an
//!   error, when Carvepath isn't installed.
//! - **Any host command that fails ends the add-on's whole run and undoes it,** even when the
//!   add-on handles the error. So everything that could fail is checked first: Carvepath
//!   installed, every entry found, the host-call budget.
//! - **A plugin run from another plugin reaches no folder at all.** SolidCraft also runs the
//!   form's dialog hook for every field the caller leaves out, and Carvepath's hook fills the Tool
//!   from its Tool Database, whose file it then can't read. So every request names Carvepath's
//!   Tool › None ([`NO_TOOL`]): the sizes given are used as they are. Needs Carvepath 0.3.0.
//! - **Carvepath reads a toolpath form in its Job Setup's units,** whatever the form's `units`
//!   says. Requests are written in mm and converted for an inch job ([`in_job_units`]).
//! - **Undeclared params are refused** by the host ("is not an input of this entry").
//!
//! Nothing here calls SolidCraft directly: the add-on passes its own host as a [`Host`], so this
//! crate is unit-tested natively.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo))]

use serde_json::{Value, json};
use std::borrow::Cow;

/// The design metadata key Carvepath keeps its job (its toolpaths) under.
pub const JOB_KEY: &str = "org.carvepath.job";

/// The design metadata key Carvepath keeps its Job Setup under.
pub const SETUP_KEY: &str = "org.carvepath.setup";

/// Carvepath's Tool choice for no Tool Database tool: the form's own sizes, speeds and feeds.
pub const NO_TOOL: &str = "none";

/// The most host commands one run may make (SolidCraft's limit is 256; a little is kept back).
pub const CALL_BUDGET: usize = 250;

/// The add-on's host: SolidCraft's `commands::run`, through the add-on's own bindings.
pub trait Host {
    type Error;
    /// Run SolidCraft command `command` with `params`; its reply as JSON.
    fn run(&mut self, command: &str, params: &Value) -> Result<Value, Self::Error>;
    /// Host commands this run has made so far.
    fn calls(&self) -> usize;
    /// An error of the add-on's own kind, for a run that would go past [`CALL_BUDGET`].
    fn over_budget(&self, message: String) -> Self::Error;
}

/// One toolpath to ask Carvepath for: its form (`entry`), the sketch whose profiles or curves it
/// cuts, and the form's params in mm, all but the picks (added once the sketch exists).
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub entry: &'static str,
    pub sketch: String,
    pub params: Value,
}

impl Request {
    /// A request for form `entry` over `sketch`'s profiles; `params` in mm, naming the toolpath.
    pub fn new(entry: &'static str, sketch: impl Into<String>, params: Value) -> Self {
        let mut params = params;
        params["units"] = json!("mm");
        params["tool"] = json!(NO_TOOL);
        Request { entry, sketch: sketch.into(), params }
    }

    /// Cut with the design's tool `key` ("T5", from [`design_tools`]) instead of the request's own
    /// sizes, or with those (Tool › None) when None. With a tool, the fields Carvepath fills from it
    /// for the job's material and machine are left to it: its diameter, angle and tip, kind, pass
    /// depth, stepover, feeds and speed. (Carvepath's form hook fills them in a run another plugin
    /// starts too.)
    pub fn with_tool(mut self, key: Option<String>) -> Self {
        let Some(key) = key else { return self };
        if let Some(o) = self.params.as_object_mut() {
            for f in TOOL_FIELDS {
                o.remove(*f);
            }
        }
        self.params["tool"] = json!(key);
        self
    }

    /// The toolpath's name.
    pub fn name(&self) -> &str {
        self.params["name"].as_str().unwrap_or_default()
    }
}

/// The fields of Carvepath's toolpath forms that its hook fills from a Tool Database tool.
const TOOL_FIELDS: &[&str] = &["tool_diameter", "bit_angle_deg", "tip_diameter", "tool_type", "pass_depth", "stepover", "feed", "plunge_feed", "rpm"];

/// The lengths and feeds of Carvepath's toolpath forms, which it reads in the Job Setup's units.
/// From Carvepath's `units_table.rs` (profile, pocket, drilling, chamfer, quick-engrave, fluting).
const LENGTHS: &[&str] = &[
    "depth",
    "tool_diameter",
    "allowance",
    "final_pass",
    "peck",
    "min_diameter",
    "max_diameter",
    "width",
    "tip_diameter",
    "pass_depth",
    "tab_spacing",
    "tab_length",
    "tab_thickness",
    "ramp_length",
    "fill_stepover",
];
const FEEDS: &[&str] = &["feed", "plunge_feed"];

/// The design's copy of its tool database, kept by Carvepath 0.4.0 and later
/// (`{"library": name, "database": …}`): what a run another plugin starts uses, as it can't read
/// the database's file.
pub const TOOLS_KEY: &str = "org.carvepath.tools";

/// A tool of the design's tool database, as an add-on needs it to pick a form and check a choice.
#[derive(Debug, Clone, PartialEq)]
pub struct DesignTool {
    /// Its number on the job's machine: what Carvepath's Tool field takes as "T<number>".
    pub number: u32,
    pub name: String,
    /// Carvepath's word for its kind: end_mill, ball_nose, bull_nose, tapered_ball_nose, v_bit,
    /// drill, laser…
    pub kind: String,
    /// mm.
    pub diameter: f64,
    /// A V-bit's included angle, degrees.
    pub angle_deg: f64,
}

impl DesignTool {
    /// "T5", as Carvepath's Tool field takes it.
    pub fn key(&self) -> String {
        format!("T{}", self.number)
    }
}

/// Why a run another plugin starts can't touch the design's tools, if it can't: a Tool Database
/// is loaded for the design but Carvepath hasn't kept a copy of it (a design from before 0.4.0).
/// Such a run must then pass Tool › None and must not set the Job Setup, whose panel update would
/// read the database's file, which a nested run may not do (and a refused read ends the run).
pub fn tools_unkept(metadata: &Value) -> Option<String> {
    let library = metadata[SETUP_KEY]["library"].as_str()?;
    (metadata[TOOLS_KEY]["library"].as_str() != Some(library)).then(|| {
        format!("Carvepath hasn't kept a copy of this design's Tool Database ({library}) yet: open it once with Carvepath's Setup › Tool Database (Carvepath 0.4.0 or later)")
    })
}

/// The design's numbered tools on the job's machine, from Carvepath's copy of its database; Err
/// says why there are none to use.
pub fn design_tools(metadata: &Value) -> Result<Vec<DesignTool>, String> {
    let setup = &metadata[SETUP_KEY];
    if setup["library"].as_str().is_none() {
        return Err("no Tool Database is loaded for this design: load one with Carvepath's Setup › Tool Database".into());
    }
    if let Some(why) = tools_unkept(metadata) {
        return Err(why);
    }
    let db = &metadata[TOOLS_KEY]["database"];
    let machine = setup["machine_name"].as_str().or_else(|| db["machines"][0].as_str()).unwrap_or_default();
    let mut tools = vec![];
    for t in db["groups"].as_array().into_iter().flatten().flat_map(|g| g["tools"].as_array().into_iter().flatten()) {
        let number = t["numbers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|n| n["machine"].as_str().is_some_and(|m| m.eq_ignore_ascii_case(machine)))
            .and_then(|n| n["number"].as_u64());
        let Some(number) = number else { continue };
        tools.push(DesignTool {
            number: number as u32,
            name: t["name"].as_str().unwrap_or_default().to_string(),
            kind: t["geometry"]["kind"].as_str().unwrap_or_default().to_string(),
            diameter: t["geometry"]["diameter"].as_f64().unwrap_or(0.0),
            angle_deg: t["geometry"]["angle_deg"].as_f64().unwrap_or(90.0),
        });
    }
    Ok(tools)
}

/// The materials of the design's tool database (Carvepath's copy of it): what Job Setup's
/// Material takes (Carvepath 0.4.0 and later), its tools' feeds and speeds being that material's.
pub fn design_materials(metadata: &Value) -> Vec<String> {
    if tools_unkept(metadata).is_some() || metadata[SETUP_KEY]["library"].as_str().is_none() {
        return vec![];
    }
    metadata[TOOLS_KEY]["database"]["materials"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect()
}

/// The Job Setup's material size, (width, height, thickness) in mm, when there is one.
pub fn job_size(metadata: &Value) -> Option<(f64, f64, f64)> {
    let j = &metadata[SETUP_KEY]["job"];
    Some((j["width"].as_f64()?, j["height"].as_f64()?, j["thickness"].as_f64()?))
}

/// Whether the design's Carvepath Job Setup (its [`SETUP_KEY`] metadata) is in inches.
pub fn job_in_inches(setup: Option<&Value>) -> bool {
    setup.and_then(|s| s["job"]["units"].as_str()) == Some("in")
}

/// `params` (in mm) in the job's units: an inch job gets its lengths and feeds in inches.
pub fn in_job_units(params: &mut Value, inches: bool) {
    if !inches {
        return;
    }
    for k in LENGTHS.iter().chain(FEEDS) {
        if let Some(v) = params[*k].as_f64() {
            params[*k] = json!(v / 25.4);
        }
    }
    params["units"] = json!("in");
}

/// Every profile of sketch `sketch_id` (`count` of them, as `sketch.finish` reports), picked as
/// Carvepath's forms take picks: for the forms that cut closed shapes (profile, pocket, chamfer).
pub fn picks(sketch_id: &Value, count: usize) -> Value {
    json!((0..count).map(|i| json!({ "type": "profile", "sketch": sketch_id, "index": i })).collect::<Vec<_>>())
}

/// Sketch `sketch_id`'s curves `ids` (as the drawing commands' `created.curves` give them),
/// picked as Carvepath's forms take picks: for the forms that cut lines (fluting,
/// quick-engrave, drilling). Carvepath's forms take no sketch name, so lines are picked one by one.
pub fn curve_picks(sketch_id: &Value, ids: &[String]) -> Value {
    json!(ids.iter().map(|id| json!({ "type": "external_sketch_curve", "sketch": sketch_id, "id": id })).collect::<Vec<_>>())
}

/// The add-on's toolpaths in the design's job (`ours`: every name it can make) to remove before
/// this run makes `making`, in cutting order: those it doesn't make again. Carvepath replaces a
/// remade toolpath in its place and adds a new one last, so when that would leave this run's out of
/// `making`'s order (a toolpath back after a run without it would land after the door's profile,
/// say), all of them go, and are made again in order.
pub fn stale(job: Option<&Value>, ours: &[&str], making: &[&str]) -> Vec<String> {
    let present: Vec<&str> = job
        .and_then(|j| j["toolpaths"].as_array())
        .map(|a| a.iter().filter_map(|t| t["name"].as_str()).filter(|n| ours.contains(n)).collect())
        .unwrap_or_default();
    let kept = present.iter().copied().filter(|n| making.contains(n));
    let added = making.iter().copied().filter(|n| !present.contains(n));
    let order: Vec<&str> = kept.chain(added).collect();
    let all = order != making;
    present.into_iter().filter(|n| all || !making.contains(n)).map(str::to_string).collect()
}

/// The name of the read-only folder an add-on asks for in its manifest
/// (`runtime.permissions.files`), granted SolidCraft's plugins folder when it is installed, so
/// [`Carvepath::locate`] can find Carvepath's folder in it.
pub const PLUGINS_GRANT: &str = "plugins";

/// Carvepath's folder in SolidCraft's plugins folder `plugins`: `<plugins>/carvepath`, or
/// `plugins` itself when the folder granted was Carvepath's own.
pub fn carvepath_folder(plugins: &str) -> String {
    let plugins = plugins.trim_end_matches(['/', '\\']);
    let windows = plugins.contains('\\') && !plugins.contains('/');
    let last = plugins.rsplit(['/', '\\']).next().unwrap_or_default();
    if last == "carvepath" { plugins.to_string() } else { format!("{plugins}{}carvepath", if windows { '\\' } else { '/' }) }
}

/// Carvepath, installed in `dir` (the full path of its folder in SolidCraft's plugins folder).
#[derive(Debug, Clone)]
pub struct Carvepath<'a> {
    dir: Cow<'a, str>,
}

impl<'a> Carvepath<'a> {
    /// Carvepath installed in `dir`; empty when the add-on doesn't know where.
    pub fn new(dir: &'a str) -> Self {
        Carvepath { dir: Cow::Borrowed(dir) }
    }

    /// Carvepath for add-on `addon` (its plugin id): in the folder the add-on was built with,
    /// when `built_in` names one (no host command); else in the plugins folder granted to the
    /// add-on as [`PLUGINS_GRANT`] (one host command, `plugin.grants`, in the `plugin` group the
    /// add-on already has). Neither: [`Carvepath::unavailable`] says how to grant it.
    pub fn locate<H: Host>(host: &mut H, addon: &str, built_in: &'a str) -> Result<Self, H::Error> {
        if !built_in.is_empty() {
            return Ok(Carvepath::new(built_in));
        }
        let reply = host.run("plugin.grants", &json!({}))?;
        let granted = reply["grants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| g["id"].as_str() == Some(addon))
            .flat_map(|g| g["folders"].as_array().into_iter().flatten())
            .find(|f| f["name"].as_str() == Some(PLUGINS_GRANT))
            .and_then(|f| f["folder"].as_str())
            .filter(|folder| !folder.is_empty());
        Ok(Carvepath { dir: Cow::Owned(granted.map(carvepath_folder).unwrap_or_default()) })
    }

    /// Why the add-on can't run Carvepath, if it can't.
    pub fn unavailable(&self) -> Option<&'static str> {
        self.dir.is_empty().then_some(
            "the plugin doesn't know where Carvepath is installed: install the plugin again and grant its `plugins` folder SolidCraft's plugins folder (on a Mac, ~/Library/Application Support/SolidCraft/plugins)",
        )
    }

    /// Carvepath's current approval hash for its entry `entry`; None when Carvepath isn't
    /// installed (or has no such entry). One host command.
    pub fn approval<H: Host>(&self, host: &mut H, entry: &str) -> Result<Option<String>, H::Error> {
        let reply = host.run("plugin.tools", &json!({ "name": format!("carvepath.{entry}") }))?;
        Ok(reply["tools"][0]["approval"].as_str().map(str::to_string))
    }

    /// Run Carvepath's entry `entry` with `params`, as its form's OK would. One host command.
    pub fn run<H: Host>(&self, host: &mut H, entry: &str, approval: &str, params: Value) -> Result<Value, H::Error> {
        host.run("plugin.run", &json!({ "path": self.dir.as_ref(), "named": true, "approval": approval, "entry": entry, "params": params }))
    }

    /// The design's metadata. One host command.
    pub fn metadata<H: Host>(&self, host: &mut H) -> Result<Value, H::Error> {
        Ok(host.run("document.metadata", &json!({}))?["metadata"].clone())
    }

    /// Set the fields `params` gives of the design's Job Setup (Carvepath's `job-setup` form: units,
    /// width, height, thickness…), the rest kept as they are. Returns a warning when it can't:
    /// Carvepath not installed, or a design whose tools Carvepath hasn't kept (see [`tools_unkept`]).
    pub fn set_job<H: Host>(&self, host: &mut H, metadata: &Value, params: Value) -> Result<Option<String>, H::Error> {
        let why = match (self.unavailable(), tools_unkept(metadata)) {
            (Some(why), _) => Some(why.to_string()),
            (None, Some(why)) => Some(why),
            (None, None) => None,
        };
        if let Some(why) = why {
            return Ok(Some(format!("the Job Setup wasn't set: {why}")));
        }
        let Some(approval) = self.approval(host, "job-setup")? else {
            return Ok(Some("the Job Setup wasn't set: Carvepath isn't installed".into()));
        };
        self.run(host, "job-setup", &approval, params)?;
        Ok(None)
    }

    /// Whether the design's Job Setup is in inches. One host command.
    pub fn job_in_inches<H: Host>(&self, host: &mut H) -> Result<bool, H::Error> {
        let doc = host.run("document.metadata", &json!({}))?;
        Ok(job_in_inches(doc["metadata"].get(SETUP_KEY)))
    }

    /// Remove the add-on's toolpaths from an earlier run that this run won't make again
    /// (`ours`: every name it can make; `making`: this run's). Carvepath deletes their drawings,
    /// and reads the toolpaths' sketches as it does, so call this before deleting the add-on's own
    /// sketches. Returns a warning when they had to stay (Carvepath not installed, say).
    pub fn remove_stale<H: Host>(&self, host: &mut H, ours: &[&str], making: &[&str]) -> Result<Option<String>, H::Error> {
        let doc = host.run("document.metadata", &json!({}))?;
        let stale = stale(doc["metadata"].get(JOB_KEY), ours, making);
        if stale.is_empty() {
            return Ok(None);
        }
        if let Some(why) = self.unavailable() {
            return Ok(Some(format!("the earlier run's toolpaths ({}) could not be removed: {why}", stale.join(", "))));
        }
        let Some(manage) = self.approval(host, "toolpaths-manage")? else {
            return Ok(Some(format!("Carvepath isn't installed: the earlier run's toolpaths ({}) could not be removed", stale.join(", "))));
        };
        if host.calls() + stale.len() > CALL_BUDGET {
            return Err(
                host.over_budget(format!("removing the earlier run's {} toolpaths would pass this run's {CALL_BUDGET} host commands", stale.len()))
            );
        }
        for name in &stale {
            self.run(host, "toolpaths-manage", &manage, json!({ "action": "remove", "name": name }))?;
        }
        Ok(None)
    }

    /// The approval hash of every request's entry, in order, asked once per entry; Err(warning)
    /// when Carvepath (or one of its entries) isn't installed, so nothing is made.
    pub fn approvals<H: Host>(&self, host: &mut H, requests: &[Request]) -> Result<Result<Vec<String>, String>, H::Error> {
        if let Some(why) = self.unavailable() {
            return Ok(Err(format!("{why}: the toolpaths were skipped")));
        }
        let mut known: Vec<(&str, String)> = vec![];
        let mut out = vec![];
        for r in requests {
            if let Some((_, a)) = known.iter().find(|(e, _)| *e == r.entry) {
                out.push(a.clone());
                continue;
            }
            match self.approval(host, r.entry)? {
                Some(a) => {
                    known.push((r.entry, a.clone()));
                    out.push(a);
                }
                None => return Ok(Err(format!("Carvepath isn't installed (or has no {} form): the toolpaths were skipped", r.entry))),
            }
        }
        Ok(Ok(out))
    }

    /// Host commands [`Carvepath::make`] needs for `requests`, past [`Carvepath::approvals`].
    pub fn make_calls(requests: &[Request]) -> usize {
        1 + requests.len()
    }

    /// Make each request's toolpath in order, with the picks `picks` gives for it (by its sketch,
    /// or its name where two toolpaths over one sketch pick differently: [`picks`] or
    /// [`curve_picks`]; None or none: skipped, as a sketch with nothing in it),
    /// and the hashes [`Carvepath::approvals`] gave. Returns the toolpaths made.
    pub fn make<H: Host>(
        &self,
        host: &mut H,
        requests: &[Request],
        approvals: &[String],
        picks: impl Fn(&Request) -> Option<Value>,
    ) -> Result<Vec<String>, H::Error> {
        if host.calls() + Self::make_calls(requests) > CALL_BUDGET {
            return Err(host.over_budget(format!("the toolpaths need {} more host commands than this run has left", Self::make_calls(requests))));
        }
        let inches = self.job_in_inches(host)?;
        let mut made = vec![];
        for (r, approval) in requests.iter().zip(approvals) {
            let Some(picked) = picks(r).filter(|p| p.as_array().is_some_and(|a| !a.is_empty())) else { continue };
            let mut params = r.params.clone();
            in_job_units(&mut params, inches);
            params["profiles"] = picked;
            self.run(host, r.entry, approval, params)?;
            made.push(r.name().to_string());
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that answers from a script and records what it was asked.
    #[derive(Default)]
    struct Fake {
        asked: Vec<(String, Value)>,
        tools: Vec<(String, String)>,
        metadata: Value,
    }

    impl Host for Fake {
        type Error = String;
        fn run(&mut self, command: &str, params: &Value) -> Result<Value, String> {
            self.asked.push((command.to_string(), params.clone()));
            Ok(match command {
                "plugin.tools" => {
                    let name = params["name"].as_str().unwrap_or_default();
                    let tools: Vec<Value> = self.tools.iter().filter(|(n, _)| n == name).map(|(_, a)| json!({ "approval": a })).collect();
                    json!({ "tools": tools })
                }
                "document.metadata" => json!({ "metadata": self.metadata }),
                "plugin.grants" => json!({ "grants": [
                    { "id": "carvepath", "folders": [{ "name": "plugins", "folder": "/wrong", "read": true, "write": false }] },
                    { "id": "my-addon", "folders": [
                        { "name": "other", "folder": "/other", "read": true, "write": false },
                        { "name": "plugins", "folder": "/Users/someone/Library/Application Support/SolidCraft/plugins", "read": true, "write": false },
                    ] },
                ] }),
                _ => json!({}),
            })
        }
        fn calls(&self) -> usize {
            self.asked.len()
        }
        fn over_budget(&self, message: String) -> String {
            message
        }
    }

    fn installed() -> Fake {
        Fake {
            tools: vec![
                ("carvepath.pocket".into(), "P".into()),
                ("carvepath.profile".into(), "R".into()),
                ("carvepath.toolpaths-manage".into(), "M".into()),
            ],
            metadata: json!({}),
            ..Fake::default()
        }
    }

    fn requests() -> Vec<Request> {
        vec![
            Request::new("pocket", "A", json!({ "name": "Pocket", "depth": 12.7, "tool_diameter": 6.35 })),
            Request::new("profile", "B", json!({ "name": "Profile", "depth": 19.0, "tool_diameter": 6.35 })),
            Request::new("pocket", "C", json!({ "name": "Second pocket", "depth": 3.0, "tool_diameter": 3.175 })),
        ]
    }

    #[test]
    fn a_request_names_no_library_tool_and_is_in_mm() {
        let r = Request::new("pocket", "S", json!({ "name": "P", "units": "in" }));
        assert_eq!(r.params["tool"], NO_TOOL);
        assert_eq!(r.params["units"], "mm");
        assert_eq!(r.name(), "P");
    }

    #[test]
    fn an_inch_job_gets_lengths_and_feeds_in_inches() {
        assert!(job_in_inches(Some(&json!({"job": {"units": "in"}}))));
        assert!(!job_in_inches(Some(&json!({"job": {"units": "mm"}}))));
        assert!(!job_in_inches(None));
        let mut p = json!({ "depth": 25.4, "tool_diameter": 6.35, "feed": 2540.0, "tabs": 4, "side": "outside" });
        in_job_units(&mut p, true);
        assert_eq!(p["units"], "in");
        assert!((p["depth"].as_f64().unwrap_or_default() - 1.0).abs() < 1e-12);
        assert!((p["tool_diameter"].as_f64().unwrap_or_default() - 0.25).abs() < 1e-12);
        assert!((p["feed"].as_f64().unwrap_or_default() - 100.0).abs() < 1e-12);
        assert_eq!(p["tabs"], 4, "counts stay");
        let mut m = json!({ "depth": 3.0 });
        in_job_units(&mut m, false);
        assert_eq!(m, json!({ "depth": 3.0 }));
    }

    #[test]
    fn picks_name_every_profile() {
        assert_eq!(picks(&json!(7), 2), json!([{"type": "profile", "sketch": 7, "index": 0}, {"type": "profile", "sketch": 7, "index": 1}]));
    }

    fn shop(machine_name: Option<&str>, kept: Option<&str>) -> Value {
        let mut setup = json!({"library": "shop", "job": {"units": "in", "width": 600.0, "height": 400.0, "thickness": 19.0}});
        if let Some(m) = machine_name {
            setup["machine_name"] = json!(m);
        }
        let mut meta = json!({ SETUP_KEY: setup });
        if let Some(k) = kept {
            meta[TOOLS_KEY] = json!({"library": k, "database": {"machines": ["Router"], "materials": ["Softwood", "MDF"], "groups": [{"name": "All", "tools": [
                {"name": "1/4 in end mill", "geometry": {"kind": "end_mill", "diameter": 6.35}, "numbers": [{"machine": "router", "number": 2}, {"machine": "Other", "number": 9}]},
                {"name": "90 deg V-bit", "geometry": {"kind": "v_bit", "diameter": 12.7}, "numbers": [{"machine": "Router", "number": 5}]},
                {"name": "unnumbered", "geometry": {"kind": "drill", "diameter": 3.0}, "numbers": []}
            ]}]}});
        }
        meta
    }

    #[test]
    fn a_request_with_a_tool_leaves_its_sizes_and_feeds_to_carvepath() {
        let r = Request::new(
            "fluting",
            "S",
            json!({"name": "F", "depth": 3.0, "tool_type": "v_bit", "tool_diameter": 6.0, "bit_angle_deg": 90, "feed": 1000}),
        );
        assert_eq!(r.clone().with_tool(None), r);
        let t = r.with_tool(Some("T5".into()));
        assert_eq!(t.params["tool"], "T5");
        assert_eq!(t.params["depth"], 3.0);
        assert!(["tool_type", "tool_diameter", "bit_angle_deg", "feed"].iter().all(|f| t.params.get(*f).is_none()));
    }

    #[test]
    fn design_tools_are_the_numbered_ones_on_the_jobs_machine() {
        let tools = design_tools(&shop(None, Some("shop"))).unwrap();
        assert_eq!(tools.iter().map(|t| (t.key(), t.kind.as_str())).collect::<Vec<_>>(), vec![("T2".into(), "end_mill"), ("T5".into(), "v_bit")]);
        assert_eq!(design_tools(&shop(Some("Other"), Some("shop"))).unwrap().len(), 1);
        assert!((tools[0].diameter - 6.35).abs() < 1e-9);
    }

    #[test]
    fn tools_need_a_database_and_carvepaths_copy_of_it() {
        assert!(design_tools(&json!({})).is_err());
        assert!(design_tools(&shop(None, None)).is_err());
        assert!(design_tools(&shop(None, Some("old"))).is_err());
        assert!(tools_unkept(&shop(None, None)).is_some());
        assert!(tools_unkept(&shop(None, Some("shop"))).is_none());
        // No database loaded: nothing to keep.
        assert!(tools_unkept(&json!({ SETUP_KEY: {"job": {}} })).is_none());
        assert_eq!(job_size(&shop(None, None)), Some((600.0, 400.0, 19.0)));
        assert_eq!(design_materials(&shop(None, Some("shop"))), vec!["Softwood".to_string(), "MDF".into()]);
        assert!(design_materials(&shop(None, Some("old"))).is_empty());
    }

    #[test]
    fn the_job_setup_is_left_alone_when_carvepaths_copy_is_missing() {
        let mut h = Fake::default();
        let w = Carvepath::new("/p").set_job(&mut h, &shop(None, None), json!({"thickness": "19 mm"})).unwrap();
        assert!(w.unwrap().contains("Tool Database"));
        assert!(h.asked.is_empty());
    }

    #[test]
    fn stale_is_ours_not_made_again() {
        let job = json!({"toolpaths": [{"name": "A"}, {"name": "B"}, {"name": "Someone else's"}]});
        assert_eq!(stale(Some(&job), &["A", "B"], &["A"]), vec!["B".to_string()]);
        assert!(stale(None, &["A"], &[]).is_empty());
    }

    #[test]
    fn stale_is_every_one_of_ours_when_the_order_would_be_wrong() {
        // B comes back after a run without it: Carvepath would add it after C.
        let job = json!({"toolpaths": [{"name": "A"}, {"name": "C"}, {"name": "Mine"}]});
        let ours = ["A", "B", "C"];
        assert_eq!(stale(Some(&job), &ours, &["A", "B", "C"]), vec!["A".to_string(), "C".to_string()]);
        // A new last one, or a dropped one, keeps the order.
        assert!(stale(Some(&job), &ours, &["A", "C", "B"]).is_empty());
        assert_eq!(stale(Some(&job), &ours, &["C"]), vec!["A".to_string()]);
        // Kept in the wrong order.
        assert_eq!(stale(Some(&job), &ours, &["C", "A"]).len(), 2);
    }

    #[test]
    fn approvals_ask_once_per_form() {
        let mut h = installed();
        let a = Carvepath::new("/plugins/carvepath").approvals(&mut h, &requests());
        assert_eq!(a, Ok(Ok(vec!["P".to_string(), "R".to_string(), "P".to_string()])));
        assert_eq!(h.asked.len(), 2, "pocket and profile, once each");
    }

    #[test]
    fn without_carvepath_nothing_is_made() {
        let mut h = Fake::default();
        let a = Carvepath::new("/plugins/carvepath").approvals(&mut h, &requests());
        assert!(matches!(a, Ok(Err(w)) if w.contains("isn't installed")));
        let mut h = installed();
        let a = Carvepath::new("").approvals(&mut h, &requests());
        assert!(matches!(a, Ok(Err(w)) if w.contains("doesn't know where")));
        assert!(h.asked.is_empty(), "no host command for an unconfigured build");
    }

    #[test]
    fn make_runs_each_form_with_picks_in_job_units() {
        let mut h = installed();
        h.metadata = json!({ SETUP_KEY: {"job": {"units": "in"}} });
        let cp = Carvepath::new("/plugins/carvepath");
        let approvals = vec!["P".to_string(), "R".to_string(), "P".to_string()];
        let made = cp
            .make(&mut h, &requests(), &approvals, |r| match r.sketch.as_str() {
                "A" => Some(picks(&json!(1), 2)),
                "B" => Some(curve_picks(&json!(2), &["c1".to_string()])),
                _ => Some(picks(&json!(3), 0)),
            })
            .unwrap_or_default();
        assert_eq!(made, vec!["Pocket".to_string(), "Profile".to_string()], "an empty sketch is skipped");
        let runs: Vec<&Value> = h.asked.iter().filter(|(c, _)| c == "plugin.run").map(|(_, p)| p).collect();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0]["path"], "/plugins/carvepath");
        assert_eq!(runs[0]["entry"], "pocket");
        assert_eq!(runs[0]["approval"], "P");
        assert_eq!(runs[0]["named"], true);
        assert_eq!(runs[0]["params"]["units"], "in");
        assert!((runs[0]["params"]["depth"].as_f64().unwrap_or_default() - 0.5).abs() < 1e-12);
        assert_eq!(runs[0]["params"]["profiles"].as_array().map(Vec::len), Some(2));
        assert_eq!(runs[1]["params"]["tool"], NO_TOOL);
        assert_eq!(runs[1]["params"]["profiles"], json!([{"type": "external_sketch_curve", "sketch": 2, "id": "c1"}]));
    }

    #[test]
    fn remove_stale_removes_only_what_isnt_remade() {
        let mut h = installed();
        h.metadata = json!({ JOB_KEY: {"toolpaths": [{"name": "Pocket"}, {"name": "Old"}, {"name": "Theirs"}]} });
        let w = Carvepath::new("/plugins/carvepath").remove_stale(&mut h, &["Pocket", "Old"], &["Pocket"]);
        assert_eq!(w, Ok(None));
        let removed: Vec<&Value> = h.asked.iter().filter(|(c, _)| c == "plugin.run").map(|(_, p)| &p["params"]).collect();
        assert_eq!(removed, vec![&json!({"action": "remove", "name": "Old"})]);
    }

    #[test]
    fn remove_stale_warns_without_carvepath() {
        let mut h = Fake { metadata: json!({ JOB_KEY: {"toolpaths": [{"name": "Old"}]} }), ..Fake::default() };
        let w = Carvepath::new("/plugins/carvepath").remove_stale(&mut h, &["Old"], &[]);
        assert!(matches!(w, Ok(Some(m)) if m.contains("Old")));
    }

    #[test]
    fn the_budget_is_checked_before_anything_is_made() {
        struct Spent(Fake);
        impl Host for Spent {
            type Error = String;
            fn run(&mut self, c: &str, p: &Value) -> Result<Value, String> {
                self.0.run(c, p)
            }
            fn calls(&self) -> usize {
                CALL_BUDGET - 1
            }
            fn over_budget(&self, m: String) -> String {
                m
            }
        }
        let mut h = Spent(installed());
        let r = Carvepath::new("/p").make(&mut h, &requests(), &["P".into(), "R".into(), "P".into()], |_| Some(picks(&json!(1), 1)));
        assert!(r.is_err());
        assert!(h.0.asked.is_empty(), "nothing run");
    }

    #[test]
    fn locate_finds_carvepath_in_the_plugins_folder_granted_to_the_addon() {
        let mut h = installed();
        let cp = Carvepath::locate(&mut h, "my-addon", "").unwrap();
        assert!(cp.unavailable().is_none());
        assert_eq!(h.asked, vec![("plugin.grants".to_string(), json!({}))]);
        cp.run(&mut h, "profile", "P", json!({})).unwrap();
        assert_eq!(h.asked[1].1["path"], "/Users/someone/Library/Application Support/SolidCraft/plugins/carvepath");
    }

    #[test]
    fn locate_without_the_grant_says_how_to_give_it() {
        let mut h = installed();
        let cp = Carvepath::locate(&mut h, "not-granted", "").unwrap();
        assert!(cp.unavailable().is_some_and(|why| why.contains("`plugins` folder")));
    }

    #[test]
    fn a_folder_the_build_names_wins_with_no_host_command() {
        let mut h = installed();
        let cp = Carvepath::locate(&mut h, "my-addon", "/built/carvepath").unwrap();
        assert!(h.asked.is_empty());
        cp.run(&mut h, "profile", "P", json!({})).unwrap();
        assert_eq!(h.asked[0].1["path"], "/built/carvepath");
    }

    #[test]
    fn carvepaths_folder_in_the_plugins_folder() {
        assert_eq!(carvepath_folder("/a/plugins"), "/a/plugins/carvepath");
        assert_eq!(carvepath_folder("/a/plugins/"), "/a/plugins/carvepath");
        assert_eq!(carvepath_folder("/a/plugins/carvepath"), "/a/plugins/carvepath", "Carvepath's own folder granted");
        assert_eq!(carvepath_folder(r"C:\Users\x\AppData\SolidCraft\plugins"), r"C:\Users\x\AppData\SolidCraft\plugins\carvepath");
    }
}
