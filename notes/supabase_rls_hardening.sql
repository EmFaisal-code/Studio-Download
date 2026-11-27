-- Studio Download - Supabase RLS Hardening SQL (Remediation for BUG-03)
-- Jalankan script ini di Supabase Dashboard -> SQL Editor untuk menutup eksposur PII studio_users.

-- 1. Pastikan Row Level Security (RLS) aktif pada tabel studio_users & studio_config
ALTER TABLE public.studio_users ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.studio_config ENABLE ROW LEVEL SECURITY;

-- 2. Hapus policy lama yang terlalu permisif (sesuaikan nama policy jika berbeda di dashboard Anda)
DROP POLICY IF EXISTS "Enable read access for all users" ON public.studio_users;
DROP POLICY IF EXISTS "Allow public select" ON public.studio_users;
DROP POLICY IF EXISTS "Allow anon select" ON public.studio_users;
DROP POLICY IF EXISTS "Allow anon update" ON public.studio_users;
DROP POLICY IF EXISTS "Allow anon insert" ON public.studio_users;
DROP POLICY IF EXISTS "Allow public all" ON public.studio_users;

-- 3. Cabut izin SELECT langsung ke tabel studio_users untuk role anon (mencegah kebocoran daftar user & kontak)
REVOKE SELECT ON public.studio_users FROM anon;

-- 4. Izinkan hanya membaca studio_config secara publik (untuk cek update & pengumuman)
DROP POLICY IF EXISTS "Public read studio_config" ON public.studio_config;
CREATE POLICY "Public read studio_config"
ON public.studio_config
FOR SELECT
TO anon, authenticated
USING (true);

-- 5. Gunakan RPC SECURITY DEFINER untuk sinkronisasi profil sendiri tanpa membuka akses baca semua baris
CREATE OR REPLACE FUNCTION public.upsert_studio_user(
    p_username TEXT,
    p_role TEXT DEFAULT 'Video Editor (Universal)',
    p_contact TEXT DEFAULT '',
    p_version_used TEXT DEFAULT '1.0'
)
RETURNS JSONB
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
    v_user RECORD;
BEGIN
    IF p_username IS NULL OR length(trim(p_username)) = 0 THEN
        RAISE EXCEPTION 'username is required';
    END IF;

    SELECT id, is_banned INTO v_user
    FROM public.studio_users
    WHERE username = p_username
    LIMIT 1;

    IF FOUND THEN
        UPDATE public.studio_users
        SET role = p_role,
            contact = p_contact,
            version_used = p_version_used,
            last_seen = now(),
            updated_at = now()
        WHERE id = v_user.id;

        RETURN jsonb_build_object(
            'status', 'updated',
            'id', v_user.id,
            'is_banned', COALESCE(v_user.is_banned, false)
        );
    ELSE
        INSERT INTO public.studio_users (username, role, contact, version_used, last_seen, created_at, updated_at, is_banned)
        VALUES (p_username, p_role, p_contact, p_version_used, now(), now(), now(), false)
        RETURNING id, is_banned INTO v_user;

        RETURN jsonb_build_object(
            'status', 'created',
            'id', v_user.id,
            'is_banned', COALESCE(v_user.is_banned, false)
        );
    END IF;
END;
$$;

GRANT EXECUTE ON FUNCTION public.upsert_studio_user(TEXT, TEXT, TEXT, TEXT) TO anon, authenticated;
