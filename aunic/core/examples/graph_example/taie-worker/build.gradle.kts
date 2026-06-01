plugins {
    java
}

group = "com.example"
version = "1.0.0"

repositories {
    mavenCentral()
}

dependencies {
    implementation(files("../../../../auni-java/build/libs/auni-java-0.1.0.jar"))
    implementation(fileTree(mapOf("dir" to "../../../../auni-java/target/lib", "include" to "*.jar")))
    implementation(files("../../../../Tai-e/build/tai-e-all-0.5.4-SNAPSHOT.jar"))
}

java {
    sourceCompatibility = JavaVersion.VERSION_11
    targetCompatibility = JavaVersion.VERSION_11
}

tasks.withType<JavaCompile> {
    options.encoding = "UTF-8"
}

val mergeServices by tasks.registering {
    val outputDir = File(layout.buildDirectory.asFile.get(), "tmp/merged-services")
    outputs.dir(outputDir)
    
    doLast {
        outputDir.mkdirs()
        val mergedServices = mutableMapOf<String, MutableList<String>>()
        
        configurations.runtimeClasspath.get()
            .filter { it.name.endsWith("jar") }
            .forEach { jarFile ->
                zipTree(jarFile).matching {
                    include("META-INF/services/*")
                }.files.forEach { serviceFile ->
                    val serviceName = serviceFile.name
                    if (!mergedServices.containsKey(serviceName)) {
                        mergedServices[serviceName] = mutableListOf()
                    }
                    serviceFile.readLines().forEach { line ->
                        if (line.isNotBlank() && !mergedServices[serviceName]!!.contains(line)) {
                            mergedServices[serviceName]!!.add(line)
                        }
                    }
                }
            }
        
        mergedServices.forEach { (serviceName, providers) ->
            val serviceFile = File(outputDir, serviceName)
            serviceFile.writeText(providers.joinToString("\n") + "\n")
        }
    }
}

tasks.register<Jar>("fatJar") {
    group = "build"
    description = "Creates a single jar file including all dependencies"
    manifest {
        attributes["Main-Class"] = "com.example.taie.TaieWorker"
    }
    archiveBaseName.set("taie-worker")
    duplicatesStrategy = DuplicatesStrategy.EXCLUDE
    
    dependsOn(mergeServices)
    
    from(sourceSets.main.get().output)
    
    from({
        configurations.runtimeClasspath.get().filter { it.name.endsWith("jar") }.map { zipTree(it) }
    }) {
        exclude("META-INF/*.SF")
        exclude("META-INF/*.DSA")
        exclude("META-INF/*.RSA")
        exclude("META-INF/services/**")
    }
    
    from(mergeServices.map { it.outputs.files.singleFile }) {
        into("META-INF/services")
    }
    
    with(tasks.jar.get() as CopySpec)
}
