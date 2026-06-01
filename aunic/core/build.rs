use std::process::Command;
use std::path::Path;

fn main() {
    tonic_build::configure()
        .out_dir("./src/pb")
        .compile_protos(
            &["../../proto/aunic.proto"],
            &["../../proto"],
        )
        .unwrap();

    generate_python_proto();
}

fn generate_python_proto() {
    let proto_path = Path::new("../../proto/aunic.proto");
    let proto_dir = Path::new("../../proto");
    
    let python_dirs = [
        "examples/lsptool",
    ];
    
    for dir in &python_dirs {
        let out_dir = Path::new(".").join(dir);
        if out_dir.exists() {
            println!("cargo:rerun-if-changed={}", proto_path.display());
            
            let status = Command::new("pixi")
                .args([
                    "run",
                    "python",
                    "-m",
                    "grpc_tools.protoc",
                    &format!("-I{}", proto_dir.display()),
                    &format!("--python_out={}", out_dir.display()),
                    &format!("--grpc_python_out={}", out_dir.display()),
                    &proto_path.display().to_string(),
                ])
                .current_dir(".")
                .status()
                .expect("Failed to run grpc_tools.protoc");
            
            if !status.success() {
                println!("cargo:warning=Failed to generate Python proto files for {}", dir);
            }
        }
    }
}
