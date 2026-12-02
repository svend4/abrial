# Security and evidence for a deployment

The repository provides a local application and its source. No SOC 2 Type II report, HIPAA assessment, signed BAA or independently verified deployment security report is supplied here. Describe the controls tested for a named build and environment when answering a questionnaire. Record the test date, scope, result and reviewer alongside each claim.

| Question | Evidence the project can provide | Deployment evidence to collect |
|---|---|---|
| Who can read or change records? | The API accepts a personal bearer token. A private knowledge base requires a permission. A public one permits public reads. The creator receives administrator access. | Record token issuance and revocation, mapping to users, storage and isolation tests. |
| What is logged? | A fact has an optional source and a history of changes. The application records fact mutations and knowledge-base creation. | Verify retention, restricted access, access-event logging and monitoring for the deployed services. Mutation history alone does not demonstrate a record of every read. |
| Is the network connection encrypted? | Local Compose is documented with HTTP loopback addresses. | Record the TLS termination point, enabled protocols, certificate owner and renewal test at the deployed endpoint. |
| Is stored data encrypted? | The migration describes database tables and extensions. Installing an extension alone does not encrypt data or backups. | Record volume and backup encryption settings, key ownership and a restoration exercise. |
| Has an audit been completed? | This checkout contains no independent attestation. | Supply a dated report covering the specific service if one becomes available. |

## Lookup, export and deletion requests

The service accepts arbitrary user-supplied JSON. A fact's `entity_id` identifies a domain entity. The authenticated actor in the journal identifies the person who made a change. Those identities can differ. The database has no universal mapping from a person to every property, free-text value, journal row or backup that concerns them.

1. Establish the requester's identity, the authorized knowledge bases and the precise entity identifiers for this installation. The deployment owner maintains any subject-to-entity mapping separately.
2. For each authorized base, request `GET /api/v1/facts?kb_id={uuid}&limit=100&offset=0`. Read the `facts` array, page through all results and select records using the verified mapping. Review nested values, free text, journal and backup retention separately. For a changing base, arrange a consistent database snapshot for an exhaustive export.
3. Export the reviewed fields and validate the JSON with the requester. Do not send all rows from a shared base to one individual.
4. An authorized writer corrects a verified fact with `PUT /api/v1/facts/{id}`. To remove an approved record, use `DELETE /api/v1/facts/{id}`, check HTTP 204 and confirm that a subsequent authorized GET returns 404. Keep a request record with minimal identifiers. Coordinate separate handling of retained logs and backups according to the policy for that deployment.

A successful fact deletion demonstrates removal from the live facts API. Document what was done about each additional storage location before closing a broader erasure request. [Working API example](READY_TO_USE_CODE_EXAMPLES.md)
