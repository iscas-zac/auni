#!/usr/bin/env python3
"""
Extract JRE jars for Tai-e analysis.

This script downloads and extracts JRE jar files for different Java versions
to be used by Tai-e static analysis framework.

Usage:
    python extract_jre.py <java-version> [--output-dir <dir>]

Examples:
    python extract_jre.py 21
    python extract_jre.py 17 --output-dir /path/to/JREs
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
import tarfile
from pathlib import Path


JRE_JARS_JAVA8 = [
    "rt.jar",
    "charsets.jar",
    "jce.jar",
    "jsse.jar",
    "resources.jar",
]

JRE_JARS_JAVA9_MODULES = [
    "java.base",
    "java.logging",
    "java.sql",
    "java.naming",
    "java.desktop",
    "java.management",
    "java.security.jgss",
    "java.security.sasl",
    "java.xml",
    "java.rmi",
    "java.scripting",
    "java.compiler",
]


def get_project_root():
    return Path(__file__).parent.parent


def get_taie_jres_dir():
    return get_project_root() / "Tai-e" / "java-benchmarks" / "JREs"


def find_java_home(java_version):
    """Find JAVA_HOME for a specific version using pixi or system."""
    pixi_env = get_project_root() / ".pixi" / "envs" / "default" / "lib" / "jvm"
    if pixi_env.exists():
        return pixi_env
    
    java_home = os.environ.get("JAVA_HOME")
    if java_home:
        return Path(java_home)
    
    result = subprocess.run(["which", "java"], capture_output=True, text=True)
    if result.returncode == 0:
        java_path = Path(result.stdout.strip()).resolve()
        if java_path.parent.parent.name == "bin":
            return java_path.parent.parent
    
    return None


def get_java_version(java_home):
    """Get the version of a Java installation."""
    java_exe = java_home / "bin" / "java"
    if not java_exe.exists():
        java_exe = java_home / "bin" / "java.exe"
    
    result = subprocess.run(
        [str(java_exe), "-version"],
        capture_output=True,
        text=True
    )
    
    version_line = result.stderr.split("\n")[0]
    if "version" in version_line:
        parts = version_line.split('"')
        if len(parts) >= 2:
            version_str = parts[1]
            if version_str.startswith("1."):
                return int(version_str.split(".")[1])
            else:
                return int(version_str.split(".")[0])
    return None


def extract_jars_java8(java_home, output_dir, java_version):
    """Extract JRE jars for Java 8 and below."""
    jre_lib = java_home / "jre" / "lib"
    if not jre_lib.exists():
        jre_lib = java_home / "lib"
    
    output_dir.mkdir(parents=True, exist_ok=True)
    
    extracted = []
    for jar_name in JRE_JARS_JAVA8:
        jar_path = jre_lib / jar_name
        if jar_path.exists():
            dest_path = output_dir / jar_name
            shutil.copy2(jar_path, dest_path)
            extracted.append(jar_name)
            print(f"  Copied: {jar_name}")
    
    return extracted


def extract_jars_java9_plus(java_home, output_dir, java_version):
    """Extract module jars for Java 9+ using jmods or modules file."""
    jmods_dir = java_home / "jmods"
    modules_file = java_home / "lib" / "modules"
    
    output_dir.mkdir(parents=True, exist_ok=True)
    
    if jmods_dir.exists():
        return extract_from_jmods(jmods_dir, output_dir)
    elif modules_file.exists():
        return extract_from_modules(java_home, output_dir, java_version)
    else:
        print(f"Error: Neither jmods nor modules file found")
        print(f"  jmods: {jmods_dir}")
        print(f"  modules: {modules_file}")
        return []


def extract_from_jmods(jmods_dir, output_dir):
    """Extract module jars from jmods directory."""
    extracted = []
    for module in JRE_JARS_JAVA9_MODULES:
        jmod_path = jmods_dir / f"{module}.jmod"
        if jmod_path.exists():
            jar_name = f"{module}.jar"
            dest_path = output_dir / jar_name
            
            with tempfile.TemporaryDirectory() as tmpdir:
                tmpdir = Path(tmpdir)
                extract_dir = tmpdir / "extracted"
                extract_dir.mkdir()
                
                with zipfile.ZipFile(jmod_path, 'r') as zf:
                    for member in zf.namelist():
                        if member.startswith("classes/"):
                            zf.extract(member, extract_dir)
                
                classes_dir = extract_dir / "classes"
                if classes_dir.exists() and any(classes_dir.iterdir()):
                    with zipfile.ZipFile(dest_path, 'w', zipfile.ZIP_DEFLATED) as jar:
                        for root, dirs, files in os.walk(classes_dir):
                            for file in files:
                                file_path = Path(root) / file
                                arcname = file_path.relative_to(classes_dir)
                                jar.write(file_path, arcname)
                    extracted.append(jar_name)
                    print(f"  Created: {jar_name}")
    
    return extracted


def extract_from_modules(java_home, output_dir, java_version):
    """Extract module jars from modules file using jimage."""
    jimage_exe = java_home / "bin" / "jimage"
    if not jimage_exe.exists():
        jimage_exe = java_home / "bin" / "jimage.exe"
    
    if not jimage_exe.exists():
        print("Error: jimage tool not found")
        return []
    
    print("  Using jimage to extract modules...")
    
    extracted = []
    with tempfile.TemporaryDirectory() as tmpdir:
        tmpdir = Path(tmpdir)
        extract_dir = tmpdir / "modules"
        extract_dir.mkdir()
        
        result = subprocess.run(
            [str(jimage_exe), "extract", "--dir", str(extract_dir), 
             str(java_home / "lib" / "modules")],
            capture_output=True,
            text=True
        )
        
        if result.returncode != 0:
            print(f"  Error running jimage: {result.stderr}")
            return []
        
        for module in JRE_JARS_JAVA9_MODULES:
            module_dir = extract_dir / module
            if module_dir.exists() and any(module_dir.iterdir()):
                jar_name = f"{module}.jar"
                dest_path = output_dir / jar_name
                
                with zipfile.ZipFile(dest_path, 'w', zipfile.ZIP_DEFLATED) as jar:
                    for root, dirs, files in os.walk(module_dir):
                        for file in files:
                            file_path = Path(root) / file
                            arcname = file_path.relative_to(module_dir)
                            jar.write(file_path, arcname)
                
                extracted.append(jar_name)
                print(f"  Created: {jar_name}")
    
    return extracted


def download_java_with_sdkman(java_version, output_dir):
    """Download Java using SDKMAN."""
    sdkman_dir = Path.home() / ".sdkman" / "candidates" / "java"
    
    candidates = []
    if sdkman_dir.exists():
        for d in sdkman_dir.iterdir():
            if d.is_dir() and str(java_version) in d.name:
                candidates.append(d)
    
    if candidates:
        print(f"Found existing SDKMAN Java {java_version} installation(s):")
        for i, c in enumerate(candidates):
            print(f"  [{i}] {c.name}")
        print(f"  [{len(candidates)}] Download new version")
        
        try:
            choice = int(input("Select: "))
            if 0 <= choice < len(candidates):
                return candidates[choice]
        except (ValueError, EOFError):
            pass
    
    print(f"Downloading Java {java_version} via SDKMAN...")
    sdkman_init = Path.home() / ".sdkman" / "bin" / "sdkman-init.sh"
    
    if not sdkman_init.exists():
        print("SDKMAN not found. Please install SDKMAN first:")
        print("  curl -s 'https://get.sdkman.io' | bash")
        return None
    
    result = subprocess.run(
        f"source {sdkman_init} && sdk install java {java_version}-tem",
        shell=True,
        executable="/bin/bash",
        capture_output=True,
        text=True
    )
    
    if result.returncode != 0:
        print(f"Failed to install Java: {result.stderr}")
        return None
    
    for d in sdkman_dir.iterdir():
        if d.is_dir() and str(java_version) in d.name:
            return d
    
    return None


def download_java_direct(java_version, output_dir):
    """Download Java directly from Adoptium/Eclipse Temurin."""
    import platform
    
    system = platform.system().lower()
    machine = platform.machine().lower()
    
    if machine == "x86_64":
        arch = "x64"
    elif machine == "aarch64":
        arch = "aarch64"
    else:
        arch = machine
    
    if system == "linux":
        os_name = "linux"
    elif system == "darwin":
        os_name = "mac"
    elif system == "windows":
        os_name = "windows"
    else:
        os_name = system
    
    url = f"https://api.adoptium.net/v3/binary/latest/{java_version}/ga/{os_name}/{arch}/jdk/hotspot/normal/eclipse?project=jdk"
    
    print(f"Downloading Java {java_version} from Adoptium...")
    print(f"URL: {url}")
    
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    
    with tempfile.TemporaryDirectory() as tmpdir:
        tmpdir = Path(tmpdir)
        archive_path = tmpdir / "jdk.tar.gz"
        
        try:
            with urllib.request.urlopen(req) as response:
                with open(archive_path, "wb") as f:
                    f.write(response.read())
        except Exception as e:
            print(f"Failed to download from Adoptium: {e}")
            print("Trying direct download from GitHub releases...")
            return download_java_github(java_version, output_dir)
        
        print("Extracting...")
        with tarfile.open(archive_path, 'r:gz') as tf:
            tf.extractall(tmpdir)
        
        for d in tmpdir.iterdir():
            if d.is_dir() and "jdk" in d.name.lower():
                return d
    
    return None


def download_java_github(java_version, output_dir):
    """Download Java from GitHub releases as fallback."""
    import platform
    
    system = platform.system().lower()
    machine = platform.machine().lower()
    
    if machine == "x86_64":
        arch = "x64"
    elif machine == "aarch64":
        arch = "aarch64"
    else:
        arch = machine
    
    if system == "linux":
        os_name = "linux"
    elif system == "darwin":
        os_name = "mac"
    elif system == "windows":
        os_name = "windows"
    else:
        os_name = system
    
    release_url = f"https://api.github.com/repos/adoptium/temurin{java_version}-binaries/releases/latest"
    
    try:
        req = urllib.request.Request(release_url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req) as response:
            import json
            data = json.loads(response.read().decode())
            
            for asset in data.get("assets", []):
                name = asset["name"].lower()
                if os_name in name and arch in name and "jdk" in name and name.endswith(".tar.gz"):
                    download_url = asset["browser_download_url"]
                    print(f"Found: {asset['name']}")
                    print(f"Downloading from: {download_url}")
                    
                    with tempfile.TemporaryDirectory() as tmpdir:
                        tmpdir = Path(tmpdir)
                        archive_path = tmpdir / "jdk.tar.gz"
                        
                        req2 = urllib.request.Request(download_url, headers={"User-Agent": "Mozilla/5.0"})
                        with urllib.request.urlopen(req2) as response2:
                            with open(archive_path, "wb") as f:
                                f.write(response2.read())
                        
                        print("Extracting...")
                        with tarfile.open(archive_path, 'r:gz') as tf:
                            tf.extractall(tmpdir)
                        
                        for d in tmpdir.iterdir():
                            if d.is_dir() and "jdk" in d.name.lower():
                                return d
    except Exception as e:
        print(f"Failed to download from GitHub: {e}")
    
    return None


def main():
    parser = argparse.ArgumentParser(
        description="Extract JRE jars for Tai-e analysis"
    )
    parser.add_argument(
        "java_version",
        type=int,
        help="Java version to extract (e.g., 11, 17, 21)"
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=None,
        help="Output directory for JRE jars (default: Tai-e/java-benchmarks/JREs/jre{version})"
    )
    parser.add_argument(
        "--java-home",
        type=Path,
        default=None,
        help="Java home directory to use (default: auto-detect)"
    )
    parser.add_argument(
        "--download",
        action="store_true",
        help="Download Java if not found"
    )
    parser.add_argument(
        "--use-sdkman",
        action="store_true",
        help="Use SDKMAN to download Java"
    )
    
    args = parser.parse_args()
    
    if args.output_dir:
        output_dir = args.output_dir
    else:
        output_dir = get_taie_jres_dir() / f"jre1.{args.java_version}"
    
    print(f"Target output directory: {output_dir}")
    
    java_home = args.java_home
    
    if not java_home:
        java_home = find_java_home(args.java_version)
        
        if java_home:
            found_version = get_java_version(java_home)
            print(f"Found Java {found_version} at: {java_home}")
            
            if found_version != args.java_version:
                print(f"Warning: Found Java {found_version}, but requested Java {args.java_version}")
                
                if args.download:
                    if args.use_sdkman:
                        java_home = download_java_with_sdkman(args.java_version, output_dir)
                    else:
                        java_home = download_java_direct(args.java_version, output_dir)
                else:
                    print("Use --download to download the correct version")
                    sys.exit(1)
    
    if not java_home or not java_home.exists():
        print(f"Error: Java {args.java_version} not found")
        print("Please install Java or use --download option")
        sys.exit(1)
    
    actual_version = get_java_version(java_home)
    print(f"Using Java {actual_version} from: {java_home}")
    
    print(f"\nExtracting JRE jars to: {output_dir}")
    
    if actual_version <= 8:
        extracted = extract_jars_java8(java_home, output_dir, actual_version)
    else:
        extracted = extract_jars_java9_plus(java_home, output_dir, actual_version)
    
    if extracted:
        version_file = output_dir / f"openjdk-{actual_version}.txt"
        version_file.touch()
    
    print(f"\nExtracted {len(extracted)} jar(s)")
    print("Done!")


if __name__ == "__main__":
    main()
