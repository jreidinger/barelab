# Release Process

### 1. Update Version and Changelog
1. Bump the version in `Cargo.toml`:
   ```toml
   [package]
   version = "X.Y.Z"
   ```
2. Update `Cargo.lock`:
   ```bash
   cargo check
   ```
3. Add release notes to `package/barelab.changes`:
   ```bash
   osc vc package/barelab.changes
   ```

### 2. Commit and Tag
```bash
git add Cargo.toml Cargo.lock package/barelab.changes
git commit -m "Bump version to X.Y.Z"
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin main --tags
```

### 3. Update OBS Package
In your OBS package working copy:
```bash
# Fetch git tag, build source tarball, update spec version, and vendor crates
osc service manualrun

# Check status, add/remove generated assets, and commit
osc status
osc addremove
osc ci -m "Update to version X.Y.Z"
```
