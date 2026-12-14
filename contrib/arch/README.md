# Arch Linux package

`PKGBUILD` builds `nirikara-git` from the repository's main branch.

Build and install it from a clone:

```sh
cd contrib/arch
makepkg -si
```

The CI job in `arch.yml` (move it to `.github/workflows/` to turn it on) builds it in an Arch container on each
push that touches the build, and checks it with namcap.

## Publish to the AUR

Once, with an AUR account and its SSH key:

```sh
git clone ssh://aur@aur.archlinux.org/nirikara-git.git aur
```

Then, each time the PKGBUILD changes (not for each commit: a -git package
updates its version when users build it):

```sh
cp PKGBUILD nirikara.install aur/
cd aur
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD nirikara.install .SRCINFO
git commit -m "Update"
git push
```

Keep `.SRCINFO` here in sync too: `makepkg --printsrcinfo > .SRCINFO`.
