//! `/enderio config set | get | list | save | help` (CommandConfig): reads and changes Ender IO's configuration
//! (`config.rs`) on a server. Operators of level 4 only, as Java's `CommandBase` default is; the bare `/enderio` is
//! the commands menu (`commands_menu.rs`).
//!
//! As in Java, a value set is held in memory and takes effect at once on this side; `save` writes the files, and a
//! synced value reaches players only when they next join.

use crate::config;
use mod_api::*;

/// The usages (the executor reads the words and arguments by name).
pub(crate) fn register(event: &mut RegisterCommandsEvent<'_>) {
    for usage in [
        "enderio config help [page:word]",
        "enderio config list [section:word]",
        "enderio config get <section:word> <key:word>",
        "enderio config set <section:word> <key:word> <value:text>",
        "enderio config save",
    ] {
        event.commands.push(Command::op(usage, 4).executes(|host, _source, c| {
            run(host, c);
            Ok(1)
        }));
    }
}

fn say(host: &mut dyn ServerHost, line: &str) {
    // sendMessage to the sender only (not broadcast to the other operators).
    let _ = host.commands().feedback(Text::literal(line), false);
}

fn say_tr(host: &mut dyn ServerHost, key: &str, args: Vec<Text>) {
    let _ = host.commands().feedback(Text::translate(key, args), false);
}

fn word<'a>(c: &'a CommandInvocation, name: &str) -> Option<&'a str> {
    match c.argument(name) {
        Some(CommandArgumentValue::String(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn run(host: &mut dyn ServerHost, c: &CommandInvocation) {
    let words: Vec<&str> = c.literals.iter().map(String::as_str).collect();
    match words.as_slice() {
        [.., "help"] => help(host, word(c, "page").unwrap_or("0")),
        [.., "list"] => match word(c, "section") {
            Some(section) => list_section(host, section),
            None => say(host, &config::sections().join(", ")),
        },
        [.., "get"] => get(host, word(c, "section").unwrap_or(""), word(c, "key").unwrap_or("")),
        [.., "set"] => set(host, word(c, "section").unwrap_or(""), word(c, "key").unwrap_or(""), word(c, "value").unwrap_or("")),
        [.., "save"] => {
            config::save(&*host);
            say_tr(host, "enderio.command.config.saved", Vec::new());
        }
        _ => {}
    }
}

/// The page number as CommandConfig.getPageNumber: a number clamped to 0..4, 0 for anything else.
pub(crate) fn page_number(page: &str) -> i32 {
    page.parse::<i32>().map_or(0, |n| n.clamp(0, 4))
}

fn help(host: &mut dyn ServerHost, page: &str) {
    let no = page_number(page);
    say_tr(host, &format!("enderio.command.config.help.{no}"), Vec::new());
    // Java's test is `no < 5`, which page 4 passes too: its "More with ... 5" points at nothing.
    if no < 5 {
        say_tr(host, "enderio.command.config.help.more", vec![Text::literal((no + 1).to_string())]);
    }
}

/// CommandConfig.doList(section): the section's keys, else the sections that start with the text, else those that
/// contain it.
pub(crate) fn list_lines(section: &str) -> Result<String, ()> {
    let defs = config::section_defs(section);
    if !defs.is_empty() {
        return Ok(defs.iter().map(|d| d.key).collect::<Vec<_>>().join(", "));
    }
    let all = config::sections();
    let starts: Vec<&str> = all.iter().filter(|n| n.starts_with(section)).map(String::as_str).collect();
    if !starts.is_empty() {
        return Ok(starts.join(", "));
    }
    let contains: Vec<&str> = all.iter().filter(|n| n.contains(section)).map(String::as_str).collect();
    if contains.is_empty() { Err(()) } else { Ok(contains.join(", ")) }
}

fn list_section(host: &mut dyn ServerHost, section: &str) {
    match list_lines(section) {
        Ok(line) => say(host, &line),
        Err(()) => say_tr(host, "enderio.command.config.error.section", Vec::new()),
    }
}

/// The section must hold values of its own (`!isEmpty()`): a parent category answers "No such section" as Java's does.
fn find(host: &mut dyn ServerHost, section: &str, key: &str) -> Option<&'static config::Def> {
    if config::section_defs(section).is_empty() {
        say_tr(host, "enderio.command.config.error.section", Vec::new());
        return None;
    }
    let d = config::lookup(section, key);
    if d.is_none() {
        say_tr(host, "enderio.command.config.error.key", Vec::new());
    }
    d
}

fn get(host: &mut dyn ServerHost, section: &str, key: &str) {
    if let Some(d) = find(host, section, key) {
        key_comments(host, d, section, false, false);
    }
}

fn set(host: &mut dyn ServerHost, section: &str, key: &str, value: &str) {
    let Some(d) = find(host, section, key) else { return };
    match config::set_text(d, value) {
        Ok(()) => key_comments(host, d, section, true, !d.valid().is_empty()),
        Err(possible) if !d.valid().is_empty() => say_tr(host, "enderio.command.config.error.key", vec![Text::literal(possible)]),
        Err(what) => say(host, &format!("Invalid value: {what}")),
    }
}

/// CommandConfig.sendKeyComments.
fn key_comments(host: &mut dyn ServerHost, d: &config::Def, section: &str, is_set: bool, is_valid_set: bool) {
    let comment = d.full_comment();
    if !comment.is_empty() && !is_set {
        say(host, &comment);
    }
    say(host, &format!("{section} {} = {}", d.key, config::text_of(d)));
    if !comment.contains(" (synced from server)") {
        say_tr(host, "enderio.command.config.warn.clientvalue", Vec::new());
    } else if is_set {
        say_tr(host, "enderio.command.config.warn.reconnect", Vec::new());
    }
    if comment.contains(" (must be kept in sync with server)") {
        say_tr(host, "enderio.command.config.warn.notsynced", Vec::new());
    }
    if is_set {
        if !is_valid_set {
            say_tr(host, "enderio.command.config.warn.unchecked", Vec::new());
        }
        say_tr(host, "enderio.command.config.warn.save", Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_numbers() {
        assert_eq!(page_number("3"), 3);
        assert_eq!(page_number("9"), 4);
        assert_eq!(page_number("-2"), 0);
        assert_eq!(page_number("x"), 0);
    }

    #[test]
    fn list_matches_like_java() {
        // A section with values lists its keys.
        assert!(list_lines("enderiomachines.wireless").is_ok_and(|l| l.contains("wirelessRange")));
        // A parent category lists the sections that start with it.
        assert!(list_lines("enderio.items.darksteel.pick").is_ok_and(|l| l == "enderio.items.darksteel.pickaxe"));
        // A part of a name finds sections that contain it.
        assert!(list_lines("telepad").is_ok_and(|l| l.contains("enderiomachines.telepad")));
        assert!(list_lines("nothing_like_this").is_err());
    }
}
