# Project Governance

DevPanel is an independent, MIT-licensed open-source project currently stewarded by its creator and lead maintainer.

## Current Roles

- **Lead Maintainer (`@dhirajnavghare`)**: Sets architectural direction, reviews pull requests, cuts releases, handles security advisories, and enforces the Code of Conduct.
- **Contributors**: Anyone submitting issues, discussions, documentation, templates, bug fixes, or pull requests.

## Decision Making

- **Routine fixes, templates, and docs**: Merged after passing automated CI checks and maintainer review.
- **Security-sensitive or breaking schema changes**: Require explicit design discussion, migration plan (preserving `schema_version` compatibility), automated tests, and documentation updates.
- **Major roadmap shifts**: Proposed openly via GitHub Discussions or RFC issues before implementation.

## Path to Co-Maintainership

As the community grows, regular contributors who demonstrate consistent quality, security judgment, and constructive reviews may be invited to become area maintainers (for example: Templates, macOS Packaging, Linux Backend, or Docs).

## License Continuity

DevPanel is licensed under the [MIT License](LICENSE). Any future change to licensing requires an explicit public discussion, documented compatibility review, and agreement of copyright holders where legally required.
