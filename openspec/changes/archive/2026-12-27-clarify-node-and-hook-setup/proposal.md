## Why

Reusing a saved Worker credential can silently change this Node's Server. Windows setup can also report receipt hooks as installed even when the Worker cannot receive their evidence.

## What Changes

- Check the existing Node registration before switching Servers. Show how to delete the old registration, correct any conflicting URL settings, and add the requested Server.
- Mark receipt hooks unavailable on Windows during setup. Refuse direct installation and keep removal available.
