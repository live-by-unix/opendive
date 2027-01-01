# OpenDive website

Static site (HTML/CSS/JS — no build step). Deploy to Cloudflare Pages:

1. Cloudflare dashboard → Workers & Pages → Create → Pages → Connect to Git.
2. Select `live-by-unix/opendive`, set **Build command** empty and
   **Build output directory** to `website`.
3. Or direct-upload: `npx wrangler pages deploy website --project-name opendive`.

The interactive demo (`pages/demo.html`) is fully client-side and requires
no API keys.
