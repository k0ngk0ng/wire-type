PYTHON ?= python3
DATABASE := data/wiretype-v4.sqlite3
RUNTIME_DICTIONARY := data/wiretype-v1.wtd

.PHONY: test human-evaluation-check character-audit experiment database ensure-database runtime-dictionary ensure-runtime-dictionary excel phrase-report wildcard-report golden golden-check rust-encoding-check ffi-smoke license-audit macos-package-development windows-build windows-verify windows-package-development

test: ensure-database
	PYTHONPATH=src $(PYTHON) -m unittest discover -s tests -v

human-evaluation-check: ensure-database
	PYTHONPATH=src $(PYTHON) -m unittest discover \
		-s tests -p 'test_human_evaluation.py' -v

character-audit: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.character_audit_cli \
		--database $(DATABASE) \
		--output-dir reports/character-audit-v1 \
		--limit 3500

experiment:
	PYTHONPATH=src $(PYTHON) -m wiretype.cli \
		--limit 500 \
		--cache-dir .cache/wiretype \
		--output-dir reports/characters-500

database:
	PYTHONPATH=src $(PYTHON) -m wiretype.database_cli \
		--cache-dir .cache/wiretype \
		--database $(DATABASE) \
		--report-dir reports/all-characters-v4

ensure-database:
	@if [ ! -f $(DATABASE) ]; then $(MAKE) database; fi

runtime-dictionary: ensure-database
	cargo run --release -p wiretype-cli -- \
		--database $(DATABASE) \
		compile --output $(RUNTIME_DICTIONARY)

ensure-runtime-dictionary:
	@if [ ! -f $(RUNTIME_DICTIONARY) ]; then $(MAKE) runtime-dictionary; fi

excel: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.excel_cli \
		--database $(DATABASE) \
		--output reports/wiretype-codebook.xlsx

phrase-report: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.phrase_cli \
		--database $(DATABASE) \
		--output-dir reports/phrase-analysis-v4

wildcard-report: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.wildcard_cli \
		--database $(DATABASE) \
		--output-dir reports/wildcard-analysis-v1

golden: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.golden_cli \
		--database $(DATABASE) \
		--golden tests/golden/wiretype-v1.json

golden-check: ensure-database
	PYTHONPATH=src $(PYTHON) -m wiretype.golden_cli \
		--database $(DATABASE) \
		--golden tests/golden/wiretype-v1.json \
		--check

rust-encoding-check: ensure-database
	cargo run --release -p wiretype-cli -- encoding-check

ffi-smoke: ensure-runtime-dictionary
	tests/run_ffi_smoke.sh

license-audit:
	$(PYTHON) tools/license_audit.py \
		--json reports/licenses/dependencies.json \
		--markdown reports/licenses/dependencies.md

macos-package-development: ensure-runtime-dictionary
	platforms/macos/scripts/package-development.sh

windows-build: ensure-runtime-dictionary
	platforms/windows/scripts/build-cross.sh

windows-verify: ensure-runtime-dictionary
	platforms/windows/scripts/verify-cross.sh

windows-package-development: ensure-runtime-dictionary
	platforms/windows/scripts/package-development.sh
