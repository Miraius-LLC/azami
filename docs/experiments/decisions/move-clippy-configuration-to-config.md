+++
date = "2026-12-07"
area = "Checks"
title = "Move Clippy configuration to .config"
status = "Adopted"
experiment = "Approach: set `CLIPPY_CONF_DIR` in `.cargo/config.toml:5` and keep the rules in `.config/clippy.toml:2`."
result = "Reported check: a violation stops the check. Run count and original output: unverified."
reason = "Keep lint configuration with the other repository checks. Revisit if Clippy configuration discovery changes."
+++
