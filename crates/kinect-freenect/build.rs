use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=FREENECT_LIB_DIR");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");

    // Ne lie libfreenect que lorsque la feature "freenect" est activée.
    if env::var_os("CARGO_FEATURE_FREENECT").is_none() {
        return;
    }

    // 1. Chemin explicite fourni par l'utilisateur (utile pour le bundling macOS/Windows).
    if let Ok(lib_dir) = env::var("FREENECT_LIB_DIR") {
        println!("cargo:rustc-link-search=native={lib_dir}");
        println!("cargo:rustc-link-lib=freenect");
        return;
    }

    // 2. Détection standard via pkg-config (Linux & macOS).
    if let Ok(output) = Command::new("pkg-config")
        .args(["--libs-only-L", "--libs-only-l", "libfreenect"])
        .output()
    {
        if output.status.success() {
            let flags = String::from_utf8_lossy(&output.stdout);
            let mut linked_freenect = false;
            for token in flags.split_whitespace() {
                if let Some(dir) = token.strip_prefix("-L") {
                    println!("cargo:rustc-link-search=native={dir}");
                } else if let Some(lib) = token.strip_prefix("-l") {
                    if lib == "freenect" {
                        linked_freenect = true;
                    }
                    println!("cargo:rustc-link-lib={lib}");
                }
            }
            if linked_freenect {
                return;
            }
        }
    }

    // 3. Chemins de repli courants (Homebrew macOS Apple Silicon & Intel).
    for candidate in ["/opt/homebrew/lib", "/usr/local/lib"] {
        if Path::new(candidate).exists() {
            println!("cargo:rustc-link-search=native={candidate}");
        }
    }

    println!("cargo:rustc-link-lib=freenect");
}
