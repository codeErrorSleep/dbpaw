use super::downloads;
use serde::Deserialize;
use std::{fs, path::Path, process::Command};

#[derive(Deserialize)]
pub(super) struct Preset {
    pub name: String,
    pub driver: String,
    pub coordinate: String,
    pub url: String,
}

pub(super) fn preset(name: &str) -> Preset {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/lib/jdbc-presets.json");
    let presets: Vec<Preset> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    presets.into_iter().find(|p| p.name == name).unwrap()
}

#[tokio::test]
#[ignore = "Downloads four JDBC drivers and requires JDK 17+. No database servers needed."]
async fn vendor_preset_urls() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let probe = root.join("CheckDriver.java");
    fs::write(
        &probe,
        r#"
        import java.sql.Driver;
        class CheckDriver {
            public static void main(String[] args) throws Exception {
                Driver driver = (Driver) Class.forName(args[0]).getConstructor().newInstance();
                if (!driver.acceptsURL(args[1])) throw new AssertionError(args[1]);
            }
        }"#,
    )
    .unwrap();
    for name in ["Dameng", "KingbaseES", "OceanBase", "openGauss"] {
        let p = preset(name);
        let jar = downloads::maven(root, &p.coordinate, &|_| {})
            .await
            .unwrap();
        // Each artifact gets an isolated classpath, as in a real JDBC connection.
        let status = Command::new("java")
            .current_dir(root)
            .arg("--class-path")
            .arg(root.join(jar))
            .arg(&probe)
            .arg(p.driver)
            .arg(p.url)
            .status()
            .unwrap();
        assert!(status.success(), "Driver rejected the {name} preset");
    }
}
