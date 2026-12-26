PawnIO modules
==============

`AMDFamily17.bin` and `IntelMSR.bin` are the unmodified, signed files of the official release 0.2.12 of
https://github.com/namazso/PawnIO.Modules (release_0_2_12.zip,
SHA-256 09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d). The PawnIO driver only runs modules
signed by its author, so they cannot be rebuilt here.

| File | SHA-256 |
|---|---|
| AMDFamily17.bin | dae74615761b78bdf064dfb3e136252ddcc6fc727d88f14738d0e5800d427a91 |
| IntelMSR.bin | 30a5a302283de1e080dfee99e686eca91d7e53e911095cb91a320fb961f1ce12 |

They are Copyright (C) 2025 namazso, under the GNU Lesser General Public License 2.1 or later (`COPYING`); their
source is `AMDFamily17.p` and `IntelMSR.p` in the repository above, at tag 0.2.12. ZeiLand does not link to them: it
hands them to the driver as they are, and either file can be replaced by another signed version.
