import assert from "node:assert/strict";
import test from "node:test";
import { buildConfig, releaseManifest, versionFromTag } from "./stock-portfolio-release.mjs";

test("the installer and feed use the SemVer from a supported release tag", () => {
  assert.equal(versionFromTag("v.3.13.2"), "3.13.2");
  assert.equal(versionFromTag("v.3.13.2-ext.1"), "3.13.2-ext.1");
  assert.equal(versionFromTag("v3.13.2-ext.2"), "3.13.2-ext.2");
  for (const tag of ["main", "v.3.13", "v.3.13.2-ext.01", "v.03.13.2", "v.3.70000.2"]) {
    assert.equal(versionFromTag(tag), null);
  }
});

test("tagged builds require a pinned key and branch artifacts can omit it", () => {
  assert.throws(() => buildConfig("3.13.2-ext.1", ""), /STOCK_PORTFOLIO_UPDATER_PUBLIC_KEY/);
  const branch = buildConfig(null, "");
  assert.equal(branch.plugins.updater, null);
  assert.equal(branch.bundle.createUpdaterArtifacts, false);
  const tagged = buildConfig("3.13.2-ext.1", "public-key\n");
  assert.equal(tagged.version, "3.13.2-ext.1");
  assert.equal(tagged.plugins.updater.pubkey, "public-key");
  assert.equal(tagged.plugins.updater.requireSignedVersion, true);
  assert.deepEqual(tagged.plugins.updater.endpoints, [
    "https://github.com/DragonSavA/StockPortfolio/releases/latest/download/latest.json",
  ]);
  assert.equal(tagged.bundle.createUpdaterArtifacts, true);
});

test("the update manifest targets the signed installer in the tagged release", () => {
  const date = "2026-12-07T10:00:00.000Z";
  assert.throws(() => releaseManifest("v.3.13.2-ext.1", "setup.exe", "", date));
  const manifest = releaseManifest(
    "v.3.13.2-ext.1",
    "Stock Portfolio setup.exe",
    "signature\n",
    date,
  );
  assert.equal(manifest.version, "3.13.2-ext.1");
  assert.equal(
    manifest.changelog_url,
    "https://github.com/DragonSavA/StockPortfolio/releases/tag/v.3.13.2-ext.1",
  );
  assert.deepEqual(manifest.platforms["windows-x86_64"], {
    signature: "signature",
    url: "https://github.com/DragonSavA/StockPortfolio/releases/download/v.3.13.2-ext.1/Stock%20Portfolio%20setup.exe",
  });
});
