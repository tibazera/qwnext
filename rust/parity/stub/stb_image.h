// In place of the library that the client's build downloads: parity/world.cpp links vfs.cpp but opens no archive.
#pragma once
extern "C" int stbi_zlib_decode_noheader_buffer(char* out, int outSize, const char* in, int inSize);
