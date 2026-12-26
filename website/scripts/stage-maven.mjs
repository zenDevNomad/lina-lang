import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Append releases so that existing application builds keep resolving their pins.
export const releases = [
  {
    version: "0.2.0",
    jvm: "e7f441e5099f0ae756486400989db35bc38a1acdcd0763809a68c5c6c22762fa",
    muleJar: "033d4d50b4fc53f725d960272b0e783a52a65eaa991a8cbe9204d36b04a4148d",
    mulePom: "391b5c40b5b766f2335a7777b9a575c605d4085a67d00ecb053818beeccff1de",
  },
];

async function download(repo, version, directory, file, sha256) {
  const url = `https://github.com/zenDevNomad/${repo}/releases/download/v${version}/${file}`;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} returned HTTP ${response.status}`);
  const data = new Uint8Array(await response.arrayBuffer());
  if (createHash("sha256").update(data).digest("hex") !== sha256) {
    throw new Error("Release digest mismatch for " + file);
  }
  const path = join(directory, file);
  writeFileSync(path, data, { flag: "wx" });
  return path;
}

export async function stageMaven(directory) {
  const group = join(directory, "de/ralsr/lina");
  for (const { version, jvm, muleJar, mulePom } of releases) {
    const mule = join(group, "mule-lina-connector", version);
    mkdirSync(mule, { recursive: true });
    const archive = await download("lina-lang", version, directory, `lina-jvm-${version}.zip`, jvm);
    execFileSync("unzip", ["-qn", archive, "-d", directory]);
    rmSync(archive);
    await download("mule-lina-connector", version, mule, `mule-lina-connector-${version}-mule-plugin.jar`, muleJar);
    await download("mule-lina-connector", version, mule, `mule-lina-connector-${version}.pom`, mulePom);
    for (const name of ["lina-java", "lina-spring-boot-starter", "camel-quarkus-lina", "camel-quarkus-lina-deployment", "camel-lina", "quarkus-lina", "quarkus-lina-deployment"]) {
      for (const ext of ["pom", "jar"]) {
        const file = join(group, name, version, `${name}-${version}.${ext}`);
        if (!statSync(file).size) throw new Error("Empty Maven artifact " + file);
      }
    }
  }
  for (const entry of readdirSync(group, { recursive: true })) {
    if (!/\.(jar|pom)$/.test(entry)) continue;
    const path = join(group, entry);
    const bytes = readFileSync(path);
    for (const algorithm of ["sha1", "sha256"]) {
      writeFileSync(path + "." + algorithm, createHash(algorithm).update(bytes).digest("hex") + "\n");
    }
  }
}
