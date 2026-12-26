import type { Metadata } from "next";
import React from "react";
import "./globals.css";
import { AppProvider } from "@/components/AppContext";
import { TopNav } from "@/components/TopNav";
import { Footer } from "@/components/Footer";

export const metadata: Metadata = {
  title: "Deontology Clearing — Cryptographic Commercial Registry",
  description:
    "Data-minimized Status API, RFC 6962 Merkle proof verifier, 35% anti-collusion chamber governance monitor, and zero-custody operator console.",
  icons: {
    icon: "/favicon.svg",
  },
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="es">
      <body className="min-h-screen flex flex-col bg-paper text-ink swiss-grid-bg">
        <AppProvider>
          <TopNav />
          <main className="flex-1 mx-auto w-full max-w-7xl px-4 sm:px-6 lg:px-8 py-8">
            {children}
          </main>
          <Footer />
        </AppProvider>
      </body>
    </html>
  );
}
