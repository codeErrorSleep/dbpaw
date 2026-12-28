// Only DbPaw-managed Maven paths carry artifact identity. Local JARs are opaque.
export function managedDriver(jar: string) {
  const parts = jar.split("/");
  const prefix = parts.shift();
  if (prefix === "mirrors") {
    if (!parts.shift()) return;
  } else if (prefix !== "maven") return;
  if (parts.length < 4) return;
  const filename = parts.pop();
  const version = parts.pop()!;
  const artifact = parts.pop()!;
  if (filename !== artifact + "-" + version + ".jar") return;
  const key = parts.join(".") + ":" + artifact;
  return { key, version, coordinate: key + ":" + version };
}

export function withDriverVersion(jars: string[], jar: string) {
  const driver = managedDriver(jar);
  if (!driver) return Array.from(new Set([...jars, jar]));
  // Keep the classpath position and remove duplicates from older profiles.
  let replaced = false;
  const next = jars.flatMap((current) => {
    if (managedDriver(current)?.key !== driver.key) return [current];
    if (replaced) return [];
    replaced = true;
    return [jar];
  });
  return replaced ? next : [...next, jar];
}
