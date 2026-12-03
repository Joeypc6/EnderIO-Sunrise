---
navigation:
  title: "config"
  parent: index.md
  position: 1
  icon: enderio:yeta_wrench
level: 4
---
# config

**Usage:**

- `/enderio config list [section]`: the sections (`<file>.<section>`, such as `enderiomachines.wireless`), or the keys of one; part of a name finds the sections that contain it.
- `/enderio config get <section> <key>`: the value with its comment.
- `/enderio config set <section> <key> <value>`: sets a value. It is used at once and is not written to the file until you save. A value of a kind that is chosen from a list must be one of them.
- `/enderio config save`: writes the configuration files.
- `/enderio config help [page]`: how the command works, pages 0 to 4.

A value the server syncs reaches players when they next join; one the client keeps for itself (rendering, tooltips) changes nothing on a server.
