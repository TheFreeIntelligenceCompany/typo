---
name: freepi-security-audit
description: Use for defensive reviews of application configuration, user-data handling, dependency maintenance, or verification of a security remediation the user requested. Keep the review tied to the named system and concrete evidence.
---

# FreePi Security Audit

Use this workflow to improve a system's security through routine engineering review. Start with the repository, service, configuration, or specific remediation the user identified. Read its local instructions and trace only the code paths needed to assess that scope.

## Secure configuration

- Check authentication, authorization, network exposure, filesystem permissions, and security-sensitive defaults at the relevant boundaries.
- Keep credentials out of source, logs, command arguments, and generated artifacts. Prefer the project's established secret store or protected configuration mechanism.
- Limit service and user permissions to the operations they need. Preserve existing validation and isolation controls.
- Compare checked-in defaults with the documented runtime configuration. Call out differences that change access or exposure.

## Protect user data

- Follow data from collection through storage, logs, backups, exports, and deletion. Identify where access is granted and whether the data is necessary for the requested feature.
- Preserve confidentiality in transit and at rest using the project's existing mechanisms. Avoid copying sensitive values into review notes or test output.
- Treat user-supplied files, messages, and imported records as untrusted input. Check that parsing, display, and downstream use preserve the product's boundaries.
- Describe retention and deletion behavior from code or configuration evidence. Mark unknown behavior as unknown.

## Maintain dependencies

- Inspect the manifest and lockfile entries relevant to the request. Prefer supported versions and the project's established update process.
- For a proposed update, check the package's source, release notes, compatibility constraints, and required lockfile changes.
- Keep changes focused. Run the smallest relevant build or test and report any compatibility or verification gap.

## Verify a requested remediation

1. Restate the reported behavior and expected result in concrete terms.
2. Trace the affected code and its callers to confirm the cause before editing.
3. Add or update a focused regression for the reported behavior, including a relevant boundary or failure case.
4. Make the smallest change that addresses the cause and preserves neighboring controls.
5. Inspect the final diff and run the relevant verification. Separate code changes, passing tests, observed runtime behavior, and deployment status in the report.

Report each change with its affected path, the control it preserves, how you verified it and anything you could not verify. For example, after a credential-storage fix, check the permissions on a newly written file and verify that a failed save leaves the last good file intact.
