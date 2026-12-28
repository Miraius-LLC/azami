# The published windows-permissions 0.2.4 crate declares MIT but its source
# omits the license file. Review the attribution again on any version change.
([.licenses[].used_by[].crate | select(.name == "windows-permissions") | .version]
 | unique) == ["0.2.4"]
and all(.licenses[] | select(.id == "MIT" and .source_path == null);
    (.used_by | length) > 0
    and all(.used_by[].crate; .name == "windows-permissions" and .version == "0.2.4"))
