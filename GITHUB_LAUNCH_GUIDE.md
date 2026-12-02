# Preparing a public release

Use the repository's [README](README.md) as the public landing page. It links to the current build, the [local installation procedure](IMPLEMENTATION_START_GUIDE.md), the [API example](READY_TO_USE_CODE_EXAMPLES.md) and the [research catalogue](docs/INDEX.md). Use the actual repository URL of the release when publishing links.

1. Create a release candidate and record its commit. Run the CI jobs, start the candidate against a clean volume and verify a restart against the same volume.
2. Run `node docs/tools/check-docs.mjs` to validate local documentation links and archival navigation. Run the [live API example](READY_TO_USE_CODE_EXAMPLES.md) on the candidate and walk through its UI with synthetic data.
3. Describe exercised features in the release notes. Show open design work from the [roadmap](docs/strategic_roadmap_2026-2029.md) separately, with due dates identified as targets.
4. Describe historical material with the [archive note](docs/HISTORICAL_MATERIALS.md). Record the scope and provenance of assets included with the release.
5. Use the [contribution guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md) for community participation. Link to evidence for claims about customers, measured performance and security. Use the [security evidence guide](SECURITY_COMPLIANCE_CHECKLIST.md) for deployment questions.
