# carvepath-addon

> **Deprecated**, with Carvepath. CNC routing for SolidCraft has moved to **Routing**, a specialty
> tab built into SolidCraft. Plugins now make their toolpaths with its own `routing.*` commands,
> so no add-on is needed. See [Routing's README](https://github.com/CAMCarve/routing#install) to install it. No new versions will follow 0.6.2.

For [SolidCraft](https://github.com/tangency-labs/solidcraft) plugins that make
[Carvepath](https://github.com/CAMCarve/Carvepath) toolpaths. An add-on draws its sketches, then
runs Carvepath's toolpath forms from inside its own run, as each form's OK would. Each toolpath is
then one Carvepath made itself: drawn, timed, and editable or redrawable from its Toolpaths panel.

Needs **Carvepath 0.3.0** or newer (its Tool › None choice) and SolidCraft 0.59.0.

## Use

```toml
[dependencies]
carvepath-addon = { git = "https://github.com/CAMCarve/carvepath-addon", tag = "v0.6.0" }
```

Implement `Host` over your plugin's `commands::run`, then:

```rust
// Finds Carvepath in the plugins folder granted to the add-on as `plugins` (see below);
// a folder named at build time ("" for none) wins.
let cp = Carvepath::locate(&mut host, "my-addon", option_env!("CARVEPATH_DIR").unwrap_or(""))?;
let requests = vec![Request::new("profile", "MY_Outlines", json!({
    "name": "Door Profile", "depth": 19.0, "side": "outside", "tool_diameter": 6.35,
}))];
if let Some(w) = cp.remove_stale(&mut host, &OURS, &making)? { warnings.push(w) }
match cp.approvals(&mut host, &requests)? {
    Ok(approvals) => { /* draw the sketches, then */ cp.make(&mut host, &requests, &approvals, |request| picks_for(&request.sketch))?; }
    Err(warning) => warnings.push(warning),
}
```

Requests are written in mm and name no Tool Database tool. The crate converts them for an inch
Job Setup. The add-on gives each sketch's picks: `picks` for closed shapes (profile, pocket,
chamfer), `curve_picks` for lines (fluting, quick-engrave), by the ids the drawing commands return.

## What SolidCraft allows

- `plugin.run` takes an installed plugin only by its folder's full path, and no command a plugin
  may run reports it. So the add-on's manifest asks for a read-only folder named `plugins`:

  ```json
  "permissions": {"command_groups": ["plugin"], "files": [{"name": "plugins", "read": true, "write": false}]}
  ```

  When the add-on is installed, the user grants it SolidCraft's plugins folder (on a Mac,
  `~/Library/Application Support/SolidCraft/plugins`), and `Carvepath::locate` reads that
  folder's path from `plugin.grants`. Nothing in the folder is read. SolidCraft issue #29840 asks
  for a way to run a plugin by its id, which would make this unnecessary.
- Any host command that fails ends the add-on's whole run and undoes it, so everything that
  could fail is checked first: Carvepath installed, every form found, the 256-command budget.
- A plugin run from another plugin reaches no folder, and SolidCraft fills the fields a caller
  leaves out from the form's hook. So every request names Tool › None.

## License

Apache-2.0
