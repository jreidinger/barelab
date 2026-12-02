//! UEFI firmware discovery through QEMU firmware descriptors
//! (`docs/interop/firmware.json`), the same mechanism libvirt uses. Distros ship
//! them under `/usr/share/qemu/firmware`, and each one pairs a code image with its
//! matching NVRAM template, so 2M/4M mismatches can't happen.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UefiFirmware {
    pub code: PathBuf,
    pub vars_template: PathBuf,
    /// Firmware needs `-machine smm=on` and a secure pflash (real Secure Boot).
    pub requires_smm: bool,
}

#[derive(Deserialize)]
struct Descriptor {
    #[serde(rename = "interface-types")]
    interface_types: Vec<String>,
    mapping: Mapping,
    targets: Vec<Target>,
    #[serde(default)]
    features: Vec<String>,
}

#[derive(Deserialize)]
struct Mapping {
    device: String,
    executable: Option<FlashFile>,
    #[serde(rename = "nvram-template")]
    nvram_template: Option<FlashFile>,
}

#[derive(Deserialize)]
struct FlashFile {
    filename: PathBuf,
    format: String,
}

#[derive(Deserialize)]
struct Target {
    architecture: String,
    machines: Vec<String>,
}

/// Search directories, highest priority first. A file name in a higher-priority
/// directory overrides the same name below it (per the QEMU spec).
fn descriptor_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(base) = directories::BaseDirs::new() {
        dirs.push(base.config_dir().join("qemu/firmware"));
    }
    dirs.push("/etc/qemu/firmware".into());
    dirs.push("/usr/share/qemu/firmware".into());
    dirs
}

/// Pick firmware from `(file name, descriptor json)` pairs that are already sorted by
/// priority. Pure, so it can be unit-tested.
fn select<'a>(
    descriptors: impl IntoIterator<Item = (&'a str, &'a str)>,
    secure_boot: bool,
) -> Option<UefiFirmware> {
    let mut candidates: Vec<(bool, UefiFirmware)> = Vec::new();
    for (name, json) in descriptors {
        let Ok(d) = serde_json::from_str::<Descriptor>(json) else {
            tracing::debug!(descriptor = name, "Skipping unparsable firmware descriptor");
            continue;
        };
        let has = |f: &str| d.features.iter().any(|x| x == f);
        let (Some(code), Some(vars)) = (d.mapping.executable, d.mapping.nvram_template) else {
            continue;
        };
        let usable = d.interface_types.iter().any(|t| t == "uefi")
            && d.mapping.device == "flash"
            // our vars files are raw (also existing VMs'); keep both images raw
            && code.format == "raw"
            && vars.format == "raw"
            && d.targets.iter().any(|t| {
                t.architecture == "x86_64" && t.machines.iter().any(|m| m.starts_with("pc-q35"))
            })
            // confidential-computing builds don't boot normal guests
            && !d.features.iter().any(|f| f.starts_with("amd-sev") || f == "intel-tdx")
            && has("secure-boot") == secure_boot;
        if !usable {
            continue;
        }
        // Secure Boot: prefer enrolled keys (MS/distro) plus SMM. Plain UEFI: prefer
        // no pre-enrolled keys.
        let preferred = if secure_boot {
            has("enrolled-keys") && has("requires-smm")
        } else {
            !has("enrolled-keys")
        };
        candidates.push((
            preferred,
            UefiFirmware {
                code: code.filename,
                vars_template: vars.filename,
                requires_smm: has("requires-smm"),
            },
        ));
    }
    let pick = candidates
        .iter()
        .position(|(preferred, _)| *preferred)
        .unwrap_or(0);
    (!candidates.is_empty()).then(|| candidates.swap_remove(pick).1)
}

fn discover(secure_boot: bool) -> Option<UefiFirmware> {
    // BTreeMap: sorted by file name (the priority order), first dir wins on clashes.
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for dir in descriptor_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".json") || files.contains_key(&name) {
                continue;
            }
            if let Ok(json) = fs::read_to_string(entry.path()) {
                files.insert(name, json);
            }
        }
    }
    select(
        files.iter().map(|(n, j)| (n.as_str(), j.as_str())),
        secure_boot,
    )
    .filter(|fw| exists(&fw.code) && exists(&fw.vars_template))
}

fn exists(p: &Path) -> bool {
    p.is_file()
}

/// Cached: descriptors don't change while the app runs, and this is consulted
/// from the render path (form warnings).
pub fn find_uefi_firmware(secure_boot: bool) -> Option<&'static UefiFirmware> {
    static PLAIN: OnceLock<Option<UefiFirmware>> = OnceLock::new();
    static SECURE: OnceLock<Option<UefiFirmware>> = OnceLock::new();
    let cell = if secure_boot { &SECURE } else { &PLAIN };
    cell.get_or_init(|| discover(secure_boot)).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(code: &str, fmt: &str, machines: &str, features: &str) -> String {
        format!(
            r#"{{"interface-types":["uefi"],
                "mapping":{{"device":"flash",
                  "executable":{{"filename":"{code}","format":"{fmt}"}},
                  "nvram-template":{{"filename":"{code}.vars","format":"{fmt}"}}}},
                "targets":[{{"architecture":"x86_64","machines":[{machines}]}}],
                "features":[{features}]}}"#
        )
    }

    #[test]
    fn test_select_firmware() {
        let q35 = r#""pc-q35-*""#;
        let both = r#""pc-i440fx-*","pc-q35-*""#;
        let list = [
            ("50-secure-qcow2.json", desc("/sq", "qcow2", q35, r#""secure-boot","enrolled-keys","requires-smm""#)),
            ("51-secure-nokeys.json", desc("/s0", "raw", q35, r#""secure-boot","requires-smm""#)),
            ("51-secure-ms.json", desc("/sms", "raw", q35, r#""secure-boot","enrolled-keys","requires-smm""#)),
            ("61-plain-ms.json", desc("/pms", "raw", both, r#""secure-boot","enrolled-keys""#)),
            ("61-plain.json", desc("/p", "raw", both, r#""acpi-s3""#)),
            ("62-sev.json", desc("/sev", "raw", both, r#""amd-sev""#)),
            ("70-bios.json", r#"{"interface-types":["bios"],"mapping":{"device":"memory"},"targets":[],"features":[]}"#.to_string()),
            ("80-broken.json", "{not json".to_string()),
        ];
        let it = || list.iter().map(|(n, j)| (*n, j.as_str()));

        let sb = select(it(), true).unwrap();
        assert_eq!(sb.code, PathBuf::from("/sms")); // raw, enrolled keys, SMM
        assert!(sb.requires_smm);

        let plain = select(it(), false).unwrap();
        assert_eq!(plain.code, PathBuf::from("/p"));
        assert!(!plain.requires_smm);

        // falls back to a non-preferred candidate when that's all there is
        let only_nokeys = [("51.json", desc("/s0", "raw", q35, r#""secure-boot""#))];
        let fw = select(only_nokeys.iter().map(|(n, j)| (*n, j.as_str())), true).unwrap();
        assert_eq!(fw.code, PathBuf::from("/s0"));

        assert!(select(std::iter::empty(), false).is_none());
    }
}
