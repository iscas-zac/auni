plugins {
    java
    id("com.gradleup.shadow") version "9.4.1"
    id("com.google.protobuf") version "0.9.4"
}

group = "com.aunic"
version = "0.1.0"

repositories {
    mavenCentral()
}

val grpcVersion = "1.58.0"
val protobufVersion = "3.24.0"

dependencies {
    implementation("com.google.code.gson:gson:2.8.8")
    implementation("io.grpc:grpc-netty-shaded:${grpcVersion}")
    implementation("io.grpc:grpc-protobuf:${grpcVersion}")
    implementation("io.grpc:grpc-stub:${grpcVersion}")
    implementation("com.google.protobuf:protobuf-java:${protobufVersion}")
    implementation("javax.annotation:javax.annotation-api:1.3.2")
    implementation("com.github.javaparser:javaparser-core:3.26.4")
    
    testImplementation("org.junit.jupiter:junit-jupiter-api:5.8.2")
    testRuntimeOnly("org.junit.jupiter:junit-jupiter-engine:5.8.2")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher:1.10.2")
}

java {
    sourceCompatibility = JavaVersion.VERSION_11
    targetCompatibility = JavaVersion.VERSION_11
}

protobuf {
    protoc {
        artifact = "com.google.protobuf:protoc:${protobufVersion}"
    }
    plugins {
        create("grpc") {
            artifact = "io.grpc:protoc-gen-grpc-java:${grpcVersion}"
        }
    }
    generateProtoTasks {
        all().forEach {
            it.plugins {
                create("grpc")
            }
        }
    }
}

sourceSets {
    main {
        proto {
            srcDir("../proto")
        }
        java {
            srcDirs("src/main/java", "build/generated/source/proto/main/grpc", "build/generated/source/proto/main/java")
        }
    }
}

tasks.withType<JavaCompile> {
    options.encoding = "UTF-8"
}

tasks.test {
    useJUnitPlatform()
}

tasks.register<Jar>("fatJar") {
    group = "build"
    description = "Creates a single jar file including all dependencies"
    manifest {
        attributes["Main-Class"] = "com.aunic.examples.PingPongWorker"
    }
    archiveBaseName.set("aunic-java-all")
    from(
        configurations.runtimeClasspath.get().map {
            if (it.isDirectory) it else zipTree(it)
        }
    )
    duplicatesStrategy = DuplicatesStrategy.EXCLUDE
    with(tasks.jar.get() as CopySpec)
}

tasks.register<Jar>("cfgWorkerJar") {
    group = "build"
    dependsOn("shadowJar")
    doLast {
        val shadowJar = layout.buildDirectory.file("libs/auni-java-cfg-worker-${version}-all.jar").get().asFile
        val targetJar = layout.buildDirectory.file("libs/auni-java-cfg-worker-${version}.jar").get().asFile
        shadowJar.copyTo(targetJar, overwrite = true)
    }
}

tasks.shadowJar {
    archiveBaseName.set("auni-java-cfg-worker")
    archiveClassifier.set("all")
    mergeServiceFiles()
    manifest {
        attributes["Main-Class"] = "com.aunic.cfg.CfgWorker"
    }
}

tasks.register<Copy>("deployJar") {
    group = "build"
    description = "Copies JAR and dependencies to target/ directory"
    from(tasks.jar)
    into("target")
    rename { "aunic-java-${version}.jar" }
}

tasks.register<Copy>("deployLibs") {
    group = "build"
    description = "Copies runtime dependencies to target/lib/"
    from(configurations.runtimeClasspath)
    into("target/lib")
}

tasks.register("deploy") {
    group = "build"
    description = "Deploys JAR and dependencies to target/"
    dependsOn("deployJar", "deployLibs")
}

tasks.named("build") {
    finalizedBy("deploy")
}
