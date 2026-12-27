use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=agent/DbPawJdbc.java");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    let javac = env::var_os("JAVA_HOME")
        .map(|home| PathBuf::from(home).join("bin/javac"))
        .unwrap_or_else(|| "javac".into());
    let status = Command::new(javac)
        .args(["--release", "17", "-proc:none", "-encoding", "UTF-8", "-d"])
        .arg(env::var_os("OUT_DIR").unwrap())
        .arg("agent/DbPawJdbc.java")
        .status()
        .expect("Install JDK 17+ to build the bundled JDBC agent");
    assert!(status.success(), "JDBC agent compilation requires JDK 17+");
}
