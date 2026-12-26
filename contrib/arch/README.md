# Arch Linux package

`PKGBUILD` builds `nirikara-git` from the repository's main branch.

To install it from our pacman repository, see [the README](../../README.md#install).
Or build and install it from a clone:

```sh
cd contrib/arch
makepkg -si
```

## The pacman repository

`.github/workflows/arch.yml` runs on each push to main that touches the code. It
builds the package in an Arch container and checks it with namcap. When the checks
pass too, it signs the package and puts it in the `repo` release on GitHub. pacman
reads this release as a repository. It only keeps the last package.

The job reads the private key from the `ARCH_REPO_KEY` secret, in the `arch-repo`
environment. Only the main branch may use this environment. The key has no
passphrase, and signs nothing else. To replace it, change the secret, and the
fingerprint in the README and in the install page.

Each time the PKGBUILD changes, update `.SRCINFO`: `makepkg --printsrcinfo > .SRCINFO`.
