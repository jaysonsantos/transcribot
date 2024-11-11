FROM rust:1
#RUN apt update && apt install -y
WORKDIR /usr/src/
RUN git clone https://github.com/ggerganov/whisper.cpp
WORKDIR /usr/src/whisper.cpp
RUN make -j8 main
