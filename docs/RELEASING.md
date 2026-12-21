# Releasing DiamondDisk

Tag a version and push the tag. GitHub Actions builds every installer and publishes the release.

```bash
git tag v1.0.0
git push origin v1.0.0
```

Pre-release tags such as `v1.0.0-rc1` publish as GitHub pre-releases and leave `/releases/latest` unchanged.

## Optional signing secrets

| Secret | Used for |
| :--- | :--- |
| `APPLE_CERTIFICATE_P12` | macOS signing identity material, when present |
| `APPLE_CERTIFICATE_PASSWORD` | Password for the `.p12` |
| `APPLE_NOTARY_KEY` | App Store Connect API key for notarization |
| `WINDOWS_CERT_PFX` | Authenticode certificate |
| `WINDOWS_CERT_PASSWORD` | Password for the `.pfx` |

If the secrets are absent, the workflow still publishes unsigned artifacts.

## Artifacts

- `DiamondDisk-macOS-universal.dmg`
- `DiamondDisk-win-x64-framework-dependent.zip`
- `DiamondDisk-win-x64-self-contained.zip`
- `DiamondDisk-linux-x86_64.AppImage`
- `DiamondDisk-linux-x86_64.deb`
- `DiamondDisk-linux-x86_64.rpm`
- `SHA256SUMS.txt`
