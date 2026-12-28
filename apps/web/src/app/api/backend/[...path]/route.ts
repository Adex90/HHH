import { NextRequest, NextResponse } from "next/server";

export const dynamic = "force-dynamic";

const ALLOWED_PREFIXES = [
  "health",
  "v1/schema",
  "v1/entities",
  "v1/chambers",
  "v1/governance",
  "v1/contracts",
  "v1/api-clients",
  "v1/metrics",
  "v1/attestations",
  "v1/proofs",
  "v1/ledger",
  "v1/status",
  "v1/demo",
];

const FORWARD_REQUEST_HEADERS = [
  "content-type",
  "authorization",
  "x-api-key",
  "x-admin-api-key",
];

function resolveUpstreamBase(): string {
  const raw =
    process.env.API_INTERNAL_URL ||
    process.env.INTERNAL_API_URL ||
    process.env.NEXT_PUBLIC_API_BASE_URL ||
    "http://localhost:8080";
  return raw.trim().replace(/\/+$/, "");
}

function isAllowedPath(segments: string[]): boolean {
  if (!segments || segments.length === 0) return false;
  for (const seg of segments) {
    if (!seg || seg === "." || seg === ".." || seg.includes("/") || seg.includes("\\")) {
      return false;
    }
    if (!/^[A-Za-z0-9._:-]+$/.test(seg)) {
      return false;
    }
  }
  const joined = segments.join("/");
  return ALLOWED_PREFIXES.some(
    (prefix) => joined === prefix || joined.startsWith(`${prefix}/`)
  );
}

async function handleProxy(
  req: NextRequest,
  context: { params: Promise<{ path: string[] }> }
): Promise<NextResponse> {
  const segments = (await context.params)?.path ?? [];
  if (!isAllowedPath(segments)) {
    return NextResponse.json(
      {
        error: {
          code: "PROXY_PATH_FORBIDDEN",
          message: "Requested backend path is outside the allowlisted Deontology API surface.",
        },
      },
      { status: 403, headers: { "Cache-Control": "no-store" } }
    );
  }

  const upstreamBase = resolveUpstreamBase();
  const targetPath = segments.map(encodeURIComponent).join("/");
  const upstreamUrl = `${upstreamBase}/${targetPath}${req.nextUrl.search}`;

  const headers = new Headers();
  for (const name of FORWARD_REQUEST_HEADERS) {
    const val = req.headers.get(name);
    if (val !== null && val !== "") {
      headers.set(name, val);
    }
  }

  const init: RequestInit = {
    method: req.method,
    headers,
    cache: "no-store",
  };

  if (req.method === "POST" || req.method === "PATCH") {
    const bodyText = await req.text();
    if (bodyText.length > 0) {
      init.body = bodyText;
      if (!headers.has("content-type")) {
        headers.set("content-type", "application/json");
      }
    }
  }

  try {
    const upstreamRes = await fetch(upstreamUrl, init);
    const contentType = upstreamRes.headers.get("content-type") || "application/json";
    const body = await upstreamRes.arrayBuffer();

    const responseHeaders = new Headers({
      "Content-Type": contentType,
      "Cache-Control": "no-store",
    });
    for (const hdr of [
      "content-disposition",
      "x-optin-clause-sha256",
      "x-optin-clause-verified",
    ]) {
      const value = upstreamRes.headers.get(hdr);
      if (value) {
        responseHeaders.set(hdr, value);
      }
    }

    return new NextResponse(body, {
      status: upstreamRes.status,
      headers: responseHeaders,
    });
  } catch (err) {
    const msg = err instanceof Error ? err.message : "Failed to reach upstream API";
    return NextResponse.json(
      {
        error: {
          code: "UPSTREAM_UNREACHABLE",
          message: `Cannot reach deontology-api at ${upstreamBase}: ${msg}`,
        },
      },
      { status: 502, headers: { "Cache-Control": "no-store" } }
    );
  }
}

export async function GET(req: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  return handleProxy(req, context);
}

export async function POST(req: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  return handleProxy(req, context);
}

export async function PATCH(req: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  return handleProxy(req, context);
}
