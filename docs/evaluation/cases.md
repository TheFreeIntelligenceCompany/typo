# Historical repair cases

Agents receive the prompt and full parent source tree. A separate grader applies each production-source patch to a new parent checkout, installs the upstream test overlay, and runs the pinned selection. The gold column gives all passing tests in that selection. Parent failures show that the checks distinguish the historical defect. A passing score establishes the selected behavior. It does not certify every behavior in the project.

| Case | Upstream change | Checks failing on parent | Checks passing on gold |
|---|---|---:|---:|
| positions | [pytest-dev/pytest 40741c4a](https://github.com/pytest-dev/pytest/commit/40741c4aca50582cc9701ff01504b9e6dcd3396f) | 1 | 123 |
| fixtures | [pytest-dev/pytest d4892475](https://github.com/pytest-dev/pytest/commit/d489247505a953885a156e61d4473497cbc167ea) | 1 | 6 |
| imports | [pytest-dev/pytest 3d3ec572](https://github.com/pytest-dev/pytest/commit/3d3ec5724c6f76bc07d0631ec8061f26f9ecac4c) | 1 | 5 |
| approx | [pytest-dev/pytest 1b474e22](https://github.com/pytest-dev/pytest/commit/1b474e221d5ced2c8c73924a0087e6e24ab6cd61) | 1 | 14 |
| macros | [pallets/jinja 29035652](https://github.com/pallets/jinja/commit/2903565262e6c8971e612a2717feb430e284e4ac) | 1 | 26 |
| awaiting | [pallets/jinja a150ff74](https://github.com/pallets/jinja/commit/a150ff749a0347c41e8e353c2ce2063e8f84ab42) | 2 | 58 |
| inheritance | [pallets/jinja 051df10c](https://github.com/pallets/jinja/commit/051df10c7b95b735ee53eeb1e9c8de1eb48ead14) | 1 | 22 |
| pickling | [pallets/jinja ac3ac6c9](https://github.com/pallets/jinja/commit/ac3ac6c965462935f2d1c041ed9e28c1926bdfcc) | 1 | 1 |
| wrapping | [pallets/click a46a95c7](https://github.com/pallets/click/commit/a46a95c733d0ed72f63cd2915f2bc4a09a7179f9) | 10 | 47 |
| inputecho | [pallets/click ac0e297e](https://github.com/pallets/click/commit/ac0e297ec2d7d78455a7d18ce306996e668c4a85) | 7 | 11 |
| invocation | [pallets/click fdb65f48](https://github.com/pallets/click/commit/fdb65f4809719580436acb067410cec64433e5de) | 13 | 16 |

[Exact task instructions, test paths, selection expressions, and revisions](../../benchmarks/ci_repairs/prepare.py)
