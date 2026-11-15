<p align="center">
  <img src="{{LOGO_URL}}" width="88" height="88" alt="Cloud Mail Downloader"/>
</p>
<p align="center">
  Build of <a href="{{COMMIT_URL}}"><code>{{SHORT_SHA}}</code></a> · {{RELEASE_DATE_WITH_TIMEZONE}} · {{RELEASE_CONTEXT}}
</p>

## Download

| Platform | Architecture | File | Size | Notes |
| :-- | :-- | :-- | --: | :-- |
| **{{PLATFORM}}** | {{ARCHITECTURE}} | [**{{DOWNLOAD_LABEL}}**]({{DOWNLOAD_URL}}) | {{FILE_SIZE}} | {{PLATFORM_REQUIREMENTS}} |

> [!TIP]
> {{PLAIN_LANGUAGE_DOWNLOAD_GUIDANCE}}

## Getting started

<details open>
<summary><b>{{PLATFORM}}</b> &nbsp;<sub>{{PLATFORM_REQUIREMENTS}}</sub></summary>

{{NUMBERED_INSTALLATION_AND_STARTUP_STEPS}}

{{FIRST_LAUNCH_NOTES}}

</details>

<details>
<summary>Stopping and reopening</summary>

{{STOP_AND_RESTART_INSTRUCTIONS}}

</details>

## What's changed

### {{CHANGE_GROUP}}

- {{USER_VISIBLE_CHANGE}} <sub>[`{{SHORT_SHA}}`]({{COMMIT_URL}})</sub>

**Full changelog:** [{{CHANGELOG_LABEL}}]({{CHANGELOG_URL}})

<details>
<summary>Verification and limitations</summary>

{{ACTUAL_TEST_COVERAGE_AND_KNOWN_LIMITS}}

</details>

<details>
<summary>SHA-256 checksums</summary>

```text
{{SHA256}}  {{ASSET_FILENAME}}
```

[Download checksums]({{CHECKSUMS_URL}})

</details>

<!-- Authoring notes (omit from published release notes):
Use the app's own artwork. Link directly to uploaded assets, and take sizes and
checksums from those assets. List only platforms actually available in this
release. For the first release, link Full changelog to its commit history;
otherwise link to the comparison with the previous release. Use a date with an
explicit timezone. Keep build instructions in CONTRIBUTING.md. Never imply
notarization, automated builds or testing that did not take place.
-->
