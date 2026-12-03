---
applyTo: "design/**/*.{html,css,js}"
---

# FileFlow Frontend Instructions

- Treat the existing `design/index.html` and current design files as the baseline; inspect them before editing.
- Preserve the established visual system, responsive behaviour, navigation, and working interactions.
- Prefer small reusable UI functions/components and shared CSS tokens over duplicated markup and styles.
- Keep JavaScript modular; separate presentation, validation, API communication, and state handling.
- Use semantic HTML, accessible labels, keyboard navigation, visible focus states, and appropriate ARIA only when needed.
- Validate user input in the browser for usability, but never rely on browser validation as the security boundary.
- Do not put secrets, payment credentials, storage credentials, or privileged API keys in frontend code.
- Handle loading, empty, success, and error states consistently.
- Avoid unnecessary frameworks or dependencies; do not migrate the frontend without explicit approval.
- Test at mobile and desktop widths and check existing interactions after changes.
