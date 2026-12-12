## Approach

Pin cargo-dist and commit its generated GitHub workflow. Select the azami
package, use the standard Rust target triples, and build with the release
profile. The workflow builds and uploads release assets on a version tag.
Publish the binary archives and SHA-256 checksums. Users verify the
archive, extract it, and put the binary in a directory on their PATH.
Add a shell installer once cargo-dist can keep shell startup files
unchanged by default through configuration.

The existing Homebrew workflow continues to update the source formula
independently. The tap can switch to archive-based installation once its intended users
can retrieve the release archives and their checksums.
