"""`vl publish`: building a commit of `staging`, signing it and sending it to the installed apps.

`vellum_tools.cli` imports `.cli` directly so submodules such as `minisign` can be
imported without loading the publishing CLI and its transitive dependencies.
"""
