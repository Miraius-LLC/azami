+++
date = "2026-12-12"
area = "Distribution"
title = "Bundle third-party licenses and notices in release archives"
status = "Adopted"
experiment = "Inspect the two v0.0.1 release archives, then generate license texts and notices for the locked Azami binary dependency graph on both release targets."
result = "Both v0.0.1 archives contain the project license, but no third-party notices file. Performance: not measured."
reason = "Use a pinned cargo-about for license selection and collect upstream notices separately. Include the resulting file in both archives through cargo-dist."
+++

The allowed licenses follow the dependency policy in
[`deny.toml`](../../../.config/deny.toml). The output covers the union
of the two release graphs so both archives can carry the same reviewed
file. An upstream attribution can be required even when the package's
license text matches a standard SPDX license, so the generator also
collects separately packaged NOTICE and copyright files.

Cargo's per-target tree exposed four Apple Keychain dependencies missing
from the cargo-about result. The generator compares against both locked
trees and uses the published Apache license file for the omitted dual-
licensed crates. If another omission lacks that license choice or file,
generation stops so its license terms can be reviewed.

Keep the existing static Linux link and select AFL-2.1 for the vendored
D-Bus 1.14.4 library in `libdbus-sys` 0.2.7. Its published crate contains
the corresponding source and build recipe. Include its COPYING file,
source attributions, and the Tcl-derived code's license. The cargo-deny
exception is pinned to that crate version. System D-Bus was considered
and deferred because it would add a runtime library requirement to
the Linux binary distribution.

Include the Unicode data license used by regex-syntax and review
nested licenses separately from Cargo's manifest license. The generator
stops on an unclassified nested LICENSE or COPYING file. D-Bus's CMake
module license is excluded because the Linux library uses the crate's
cc build recipe.

Rejected a hand-maintained list because it can silently omit transitive
dependencies after lockfile updates. Rejected relying on cargo-deny alone
because passing a license policy does not provide license texts or
attributions to binary recipients. Rejected relying on cargo-about
alone because its license report does not collect separately packaged
NOTICE files.

The individual and aggregate SHA-256 checks matched for both v0.0.1
archives. The archive listings established the notice omission. The
[v0.0.1 release](../../release/v0-0-1.md#use-a-release-archive) now
provides the third-party notices as a separate asset. The original
archives and their checksum files are unchanged. This inspection did
not verify the final v0.0.2 release assets.

Commit `bfbc7d38` also adds the notice file to the container image.
The [release guide](../../release.md) documents the freshness check and
archive inspection in the assets section. A follow-up can put that
check in the numbered release procedure and verify
`/usr/share/doc/azami/THIRD-PARTY-NOTICES.txt` in the built image so a
missing image copy is detectable before publication. This additional
release gate has not been adopted.
