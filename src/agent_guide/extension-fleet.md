Compare desktop package references (hgs guide extension-fleet)

Export one schema 2 profile with package references in Settings > Extensions > Profiles.
On each authorized desktop, use a unique local alias and a fresh private output file.

  hgs extension fleet snapshot desk-a > desk-a.json

This reads the local desktop's installed inventory. A session host is a different role.
Use a trusted private channel. Verify the device and profile independently. Labels and
timestamps are operator evidence, not proof of identity. Never send account data or paths.

Make a UTF-8 fleet.json from the expected roster before collecting results. For example,

  {"schema":1,"maxAgeSeconds":3600,"devices":[
    {"device":"desk-a","group":"pilot","client":"desktop"},
    {"device":"desk-b","group":"later","client":"desktop"}]}

Insert the complete desk-a.json object as snapshot on its matching row. Leave snapshot
absent on an unavailable device. Never relabel a result. Use lowercase ASCII labels up to
40 characters, starting with a letter, then letters, digits or internal hyphens.
Optional publishers is an array of {"id":"ember.watch","key":"PUBLIC_HEX"} constraints.
Use only reviewed publisher keys. Unpinned packages compare by exact reference alone.

  hgs extension fleet compare profile.json fleet.json
  hgs extension fleet compare profile.json fleet.json --page 2 SHA
  hgs extension fleet plan profile.json fleet.json pilot

Follow nextPage with sha256 from page one. Stop on any error or changed input. Limits
are 16 KiB per profile, 4 MiB for 256 devices, 16 per page or pilot, age 1 to 86400
seconds. plan selects exactly one group. No remote commands, writes or automatic retries.

Exit 0 means the report ran. Check pageCounts and devices, including every hold.
match covers package references only. review needs source, compatibility, publisher
and permission checks. hold includes stale, unsupported, missing or mismatched evidence,
capacity, incident or conflict. Inspect extras too. This report grants no approval.
For an uncertain installation, collect fresh evidence before any further decision.
