import { appendFileSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const releaseRepository = "https://github.com/DragonSavA/StockPortfolio/releases";
const releaseFeed = releaseRepository + "/latest/download/latest.json";
const numeric = "(?:0|[1-9][0-9]*)";
const releaseTag = new RegExp(
  "^v\\.?((" +
    numeric +
    ")\\.(" +
    numeric +
    ")\\.(" +
    numeric +
    ")(?:-([0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*))?)$",
);

export function versionFromTag(tag) {
  const parsed = releaseTag.exec(tag);
  if (!parsed) return null;
  const [, version, major, minor, patch, suffix] = parsed;
  if ([major, minor, patch].some((value) => Number(value) > 65535)) return null;
  if (suffix?.split(".").some((id) => /^0[0-9]+$/.test(id))) return null;
  return version;
}

export function buildConfig(version, publicKey) {
  const key = publicKey.trim();
  if (version && !key) {
    throw new Error("Set STOCK_PORTFOLIO_UPDATER_PUBLIC_KEY before building a release tag.");
  }
  return {
    ...(version && { version }),
    bundle: { createUpdaterArtifacts: Boolean(version) },
    plugins: {
      updater: key
        ? {
            pubkey: key,
            endpoints: [releaseFeed],
            requireSignedVersion: true,
            windows: { installMode: "passive" },
          }
        : null,
    },
  };
}

export function releaseManifest(tag, installer, signature, publishedAt) {
  const version = versionFromTag(tag);
  const signed = signature.trim();
  if (!version || !signed || !/^[^/\\]+\.exe$/i.test(installer)) {
    throw new Error("An NSIS installer, its signature and a version tag are required.");
  }
  return {
    version,
    pub_date: publishedAt,
    changelog_url: releaseRepository + "/tag/" + encodeURIComponent(tag),
    platforms: {
      "windows-x86_64": {
        signature: signed,
        url:
          releaseRepository +
          "/download/" +
          encodeURIComponent(tag) +
          "/" +
          encodeURIComponent(installer),
      },
    },
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [command, path] = process.argv.slice(2);
  if (!path) throw new Error("Provide the build config path or NSIS bundle directory.");
  const tag = process.env.GITHUB_REF_TYPE === "tag" ? process.env.GITHUB_REF_NAME : "";
  const version = versionFromTag(tag ?? "");

  if (command === "configure") {
    const config = buildConfig(version, process.env.STOCK_PORTFOLIO_UPDATER_PUBLIC_KEY ?? "");
    writeFileSync(path, JSON.stringify(config, null, 2));
    if (process.env.GITHUB_OUTPUT) {
      appendFileSync(process.env.GITHUB_OUTPUT, "version=" + (version ?? "") + "\n");
    }
  } else if (command === "manifest") {
    const installers = readdirSync(path).filter((file) => file.endsWith(".exe"));
    if (installers.length !== 1) throw new Error("Expected exactly one x64 NSIS installer.");
    const installer = installers[0];
    const signature = readFileSync(join(path, installer + ".sig"), "utf8");
    const assetName = "StockPortfolio_" + version + "_x64-setup.exe";
    const manifest = releaseManifest(tag, assetName, signature, new Date().toISOString());
    if (installer !== assetName) {
      renameSync(join(path, installer), join(path, assetName));
      renameSync(join(path, installer + ".sig"), join(path, assetName + ".sig"));
    }
    writeFileSync(join(path, "latest.json"), JSON.stringify(manifest, null, 2) + "\n");
  } else {
    throw new Error("Expected configure or manifest.");
  }
}
